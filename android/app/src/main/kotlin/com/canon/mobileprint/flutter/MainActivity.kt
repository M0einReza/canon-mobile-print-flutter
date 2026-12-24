package com.canon.mobileprint.flutter

import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.hardware.usb.UsbManager
import android.media.ExifInterface
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.OpenableColumns
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.EventChannel
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.FileOutputStream
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicLong

class MainActivity : FlutterActivity() {
    companion object {
        private const val METHOD_CHANNEL = "com.canon.mobileprint.flutter/bridge"
        private const val EVENT_CHANNEL = "com.canon.mobileprint.flutter/events"
        private const val ACTION_USB_PERMISSION = "com.canon.mobileprint.USB_PERMISSION"
        private const val REQ_PICK_DOCUMENT = 4102

        // Set to false to undo single-threaded document I/O serialization.
        private const val SERIALIZE_DOC_IO = true
        private const val MAX_PENDING_EVENTS = 32
    }

    private val mainHandler = Handler(Looper.getMainLooper())
    private val ioExecutor = Executors.newCachedThreadPool()
    private val docIoExecutor = if (SERIALIZE_DOC_IO) {
        Executors.newSingleThreadExecutor()
    } else {
        ioExecutor
    }
    private val previewExecutor = Executors.newSingleThreadExecutor()
    private val printExecutor = Executors.newSingleThreadExecutor()
    private val latestPreviewSeq = AtomicLong(0)

    private var eventSink: EventChannel.EventSink? = null
    private val pendingEvents = java.util.ArrayDeque<Map<String, Any?>>()
    private var usbReceiver: BroadcastReceiver? = null
    private var pendingIncomingUris: List<Uri> = emptyList()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        CanonCore.nativeInit(applicationContext)
        pendingIncomingUris = extractIncomingUris(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        val uris = extractIncomingUris(intent)
        if (uris.isEmpty()) return
        if (eventSink != null) {
            loadUrisAsync(uris, resultToComplete = null)
        } else {
            pendingIncomingUris = uris
        }
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        CanonCore.nativeInit(applicationContext)

        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, METHOD_CHANNEL)
            .setMethodCallHandler(::handleMethodCall)

        EventChannel(flutterEngine.dartExecutor.binaryMessenger, EVENT_CHANNEL)
            .setStreamHandler(object : EventChannel.StreamHandler {
                override fun onListen(arguments: Any?, events: EventChannel.EventSink) {
                    eventSink = events
                    while (pendingEvents.isNotEmpty()) {
                        events.success(pendingEvents.removeFirst())
                    }
                }

                override fun onCancel(arguments: Any?) {
                    eventSink = null
                }
            })

        registerUsbEvents()
    }

    override fun onDestroy() {
        usbReceiver?.let {
            try {
                unregisterReceiver(it)
            } catch (_: Exception) {
            }
        }
        usbReceiver = null
        if (docIoExecutor !== ioExecutor) {
            docIoExecutor.shutdownNow()
        }
        ioExecutor.shutdownNow()
        previewExecutor.shutdownNow()
        printExecutor.shutdownNow()
        super.onDestroy()
    }

    private fun registerUsbEvents() {
        if (usbReceiver != null) return
        val filter = IntentFilter().apply {
            addAction(UsbManager.ACTION_USB_DEVICE_ATTACHED)
            addAction(UsbManager.ACTION_USB_DEVICE_DETACHED)
            addAction(ACTION_USB_PERMISSION)
        }
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context?, intent: Intent?) {
                emitEvent(mapOf("type" to "usbChanged"))
            }
        }
        if (Build.VERSION.SDK_INT >= 33) {
            registerReceiver(receiver, filter, Context.RECEIVER_EXPORTED)
        } else {
            @Suppress("UnspecifiedRegisterReceiverFlag")
            registerReceiver(receiver, filter)
        }
        usbReceiver = receiver
    }

    private fun emitEvent(payload: Map<String, Any?>) {
        mainHandler.post {
            val sink = eventSink
            if (sink != null) {
                sink.success(payload)
            } else {
                if (payload["type"] == "usbChanged") {
                    pendingEvents.removeAll { it["type"] == "usbChanged" }
                }
                while (pendingEvents.size >= MAX_PENDING_EVENTS) {
                    pendingEvents.removeFirst()
                }
                pendingEvents.addLast(payload)
            }
        }
    }

    /**
     * Push a non-fatal failure to Dart so it reaches the status line instead of
     * being swallowed. Used where a fallback exists (EXIF, display name) but the
     * user should still be able to see what went wrong.
     */
    private fun emitRecoverableError(where_: String, error: Throwable) {
        emitEvent(
            mapOf(
                "type" to "recoverableError",
                "where" to where_,
                "message" to (error.message ?: error.javaClass.simpleName),
            ),
        )
    }

    private fun handleMethodCall(call: MethodCall, result: MethodChannel.Result) {
        when (call.method) {
            "scanPrinters" -> ioExecutor.execute {
                val raw = CanonCore.nativeScanPrinters()
                val lines = raw.lines()
                if (lines.firstOrNull()?.startsWith("err\t") == true) {
                    val err = lines.first().removePrefix("err\t")
                    mainHandler.post { result.error("USB_SCAN", err, null) }
                    return@execute
                }
                val list = mutableListOf<Map<String, Any>>()
                for (line in lines.drop(1)) {
                    if (line.isBlank()) continue
                    val parts = line.split('\t')
                    if (parts.size < 6) continue
                    list.add(
                        mapOf(
                            "deviceId" to (parts[0].toIntOrNull() ?: 0),
                            "vendorId" to (parts[1].toIntOrNull() ?: 0),
                            "productId" to (parts[2].toIntOrNull() ?: 0),
                            "modelIdx" to (parts[3].toIntOrNull() ?: 0),
                            "hasPermission" to (parts[4] == "1"),
                            "deviceName" to parts[5],
                        ),
                    )
                }
                mainHandler.post { result.success(list) }
            }

            "requestPermission" -> {
                val devId = call.argument<Int>("deviceId") ?: 0
                ioExecutor.execute {
                    val ok = CanonCore.nativeRequestPermission(devId)
                    mainHandler.post { result.success(ok) }
                }
            }

            "checkPrinterStatus" -> {
                val devId = call.argument<Int>("deviceId") ?: 0
                val modelIdx = call.argument<Int>("modelIdx") ?: 0
                ioExecutor.execute {
                    val raw = CanonCore.nativeCheckPrinterStatus(devId, modelIdx)
                    mainHandler.post {
                        if (raw.startsWith("ok\t")) {
                            result.success(mapOf("ok" to true, "message" to raw.removePrefix("ok\t")))
                        } else {
                            result.success(mapOf("ok" to false, "message" to raw.removePrefix("err\t")))
                        }
                    }
                }
            }

            "pickDocument" -> {
                val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                    addCategory(Intent.CATEGORY_OPENABLE)
                    type = "*/*"
                    putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
                    putExtra(
                        Intent.EXTRA_MIME_TYPES,
                        arrayOf("application/pdf", "image/*"),
                    )
                }
                startActivityForResult(intent, REQ_PICK_DOCUMENT)
                result.success(null)
            }

            "takePendingDocument" -> {
                val uris = pendingIncomingUris
                pendingIncomingUris = emptyList()
                if (uris.isEmpty()) {
                    result.success(null)
                } else {
                    loadUrisAsync(uris, resultToComplete = result)
                }
            }

            "clearDocument" -> {
                docIoExecutor.execute {
                    CanonCore.nativeClearDocument()
                    cacheDir.listFiles { _, name ->
                        name.startsWith("canon_current") || name.startsWith("canon_img_")
                    }?.forEach { it.delete() }
                }
                result.success(null)
            }

            "validatePageRange" -> {
                val range = call.argument<String>("range") ?: ""
                val maxPages = call.argument<Int>("maxPages") ?: 1
                val res = CanonCore.nativeValidatePageRange(range, maxPages)
                if (res.startsWith("err\t")) {
                    result.success(res.removePrefix("err\t"))
                } else {
                    result.success(null)
                }
            }

            "expandPageRange" -> {
                val range = call.argument<String>("range") ?: ""
                val maxPages = call.argument<Int>("maxPages") ?: 1
                val res = CanonCore.nativeValidatePageRange(range, maxPages)
                if (res.startsWith("ok\t")) {
                    val csv = res.removePrefix("ok\t")
                    val pages = if (csv.isBlank()) {
                        emptyList()
                    } else {
                        csv.split(',').mapNotNull { it.toIntOrNull() }
                    }
                    result.success(pages)
                } else {
                    result.success(null)
                }
            }

            "renderPreview" -> {
                val seq = (call.argument<Number>("seq")?.toLong()) ?: 0L
                latestPreviewSeq.set(seq)
                val sheetStartPage = call.argument<Int>("sheetStartPage") ?: 0
                val modelIdx = call.argument<Int>("modelIdx") ?: 0
                val paperIdx = call.argument<Int>("paperIdx") ?: 0
                val scaleIdx = call.argument<Int>("scaleIdx") ?: 0
                val orientIdx = call.argument<Int>("orientIdx") ?: 0
                val marginIdx = call.argument<Int>("marginIdx") ?: 0
                val qualityIdx = call.argument<Int>("qualityIdx") ?: 0
                val darkness = call.argument<Int>("darkness") ?: 5
                val envelopeSizeIdx = call.argument<Int>("envelopeSizeIdx") ?: 1
                val tonerSave = call.argument<Boolean>("tonerSave") ?: false
                val nupCount = call.argument<Int>("nupCount") ?: 1
                val cropL = (call.argument<Number>("cropL")?.toFloat()) ?: 0f
                val cropT = (call.argument<Number>("cropT")?.toFloat()) ?: 0f
                val cropR = (call.argument<Number>("cropR")?.toFloat()) ?: 1f
                val cropB = (call.argument<Number>("cropB")?.toFloat()) ?: 1f
                val useLoadedDoc = call.argument<Boolean>("useLoadedDoc") ?: true

                previewExecutor.execute {
                    if (seq != latestPreviewSeq.get()) {
                        mainHandler.post { result.success(null) }
                        return@execute
                    }
                    val png = CanonCore.nativeRenderPreviewPng(
                        sheetStartPage,
                        modelIdx,
                        paperIdx,
                        scaleIdx,
                        orientIdx,
                        marginIdx,
                        qualityIdx,
                        darkness,
                        envelopeSizeIdx,
                        tonerSave,
                        nupCount,
                        cropL,
                        cropT,
                        cropR,
                        cropB,
                        useLoadedDoc,
                    )
                    mainHandler.post { result.success(png) }
                }
            }

            "startPrintJob" -> {
                val deviceId = call.argument<Int>("deviceId") ?: -1
                val copies = call.argument<Int>("copies") ?: 1
                val rangeStr = call.argument<String>("rangeStr") ?: "all"
                val pageOrderIdx = call.argument<Int>("pageOrderIdx") ?: 0
                val duplexIdx = call.argument<Int>("duplexIdx") ?: 0
                val modelIdx = call.argument<Int>("modelIdx") ?: 0
                val paperIdx = call.argument<Int>("paperIdx") ?: 0
                val scaleIdx = call.argument<Int>("scaleIdx") ?: 0
                val orientIdx = call.argument<Int>("orientIdx") ?: 0
                val marginIdx = call.argument<Int>("marginIdx") ?: 0
                val qualityIdx = call.argument<Int>("qualityIdx") ?: 0
                val darkness = call.argument<Int>("darkness") ?: 5
                val envelopeSizeIdx = call.argument<Int>("envelopeSizeIdx") ?: 1
                val tonerSave = call.argument<Boolean>("tonerSave") ?: false
                val nupCount = call.argument<Int>("nupCount") ?: 1
                val cropL = (call.argument<Number>("cropL")?.toFloat()) ?: 0f
                val cropT = (call.argument<Number>("cropT")?.toFloat()) ?: 0f
                val cropR = (call.argument<Number>("cropR")?.toFloat()) ?: 1f
                val cropB = (call.argument<Number>("cropB")?.toFloat()) ?: 1f
                val useLoadedDoc = call.argument<Boolean>("useLoadedDoc") ?: false

                val cb = object : CanonCore.PrintProgressCallback {
                    override fun onProgress(pct: Int, message: String) {
                        emitEvent(
                            mapOf(
                                "type" to "printProgress",
                                "pct" to pct,
                                "message" to message,
                            ),
                        )
                    }
                }

                printExecutor.execute {
                    val out = CanonCore.nativeStartPrintJob(
                        deviceId,
                        copies,
                        rangeStr,
                        pageOrderIdx,
                        duplexIdx,
                        modelIdx,
                        paperIdx,
                        scaleIdx,
                        orientIdx,
                        marginIdx,
                        qualityIdx,
                        darkness,
                        envelopeSizeIdx,
                        tonerSave,
                        nupCount,
                        cropL,
                        cropT,
                        cropR,
                        cropB,
                        useLoadedDoc,
                        cb,
                    ) ?: "err\tUnknown print error"
                    mainHandler.post {
                        if (out.startsWith("ok\t")) {
                            result.success(out.removePrefix("ok\t"))
                        } else {
                            result.error("PRINT_FAILED", out.removePrefix("err\t"), null)
                        }
                    }
                }
            }

            "cancelPrint" -> {
                CanonCore.nativeCancelAppPrint()
                result.success(null)
            }

            "getPrintLogs" -> {
                result.success(CanonCore.nativeGetPrintLogs())
            }

            "clearPrintLogs" -> {
                CanonCore.nativeClearPrintLogs()
                result.success(null)
            }

            "loadPrefs" -> {
                val prefs = getSharedPreferences("canon_prefs", Context.MODE_PRIVATE)
                result.success(prefs.getString("settings_json", "") ?: "")
            }

            "savePrefs" -> {
                val json = call.argument<String>("json") ?: ""
                getSharedPreferences("canon_prefs", Context.MODE_PRIVATE)
                    .edit()
                    .putString("settings_json", json)
                    .apply()
                result.success(null)
            }

            else -> result.notImplemented()
        }
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQ_PICK_DOCUMENT && resultCode == Activity.RESULT_OK && data != null) {
            val uris = mutableListOf<Uri>()
            val clip = data.clipData
            if (clip != null && clip.itemCount > 0) {
                for (i in 0 until clip.itemCount) {
                    clip.getItemAt(i)?.uri?.let { uris.add(it) }
                }
            } else {
                data.data?.let { uris.add(it) }
            }
            if (uris.isNotEmpty()) {
                loadUrisAsync(uris, resultToComplete = null)
            }
        }
    }

    private fun extractIncomingUris(intent: Intent?): List<Uri> {
        if (intent == null) return emptyList()
        return when (intent.action) {
            Intent.ACTION_VIEW -> listOfNotNull(intent.data)
            Intent.ACTION_SEND -> {
                val stream = if (Build.VERSION.SDK_INT >= 33) {
                    intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
                } else {
                    @Suppress("DEPRECATION")
                    intent.getParcelableExtra(Intent.EXTRA_STREAM)
                }
                val single = stream ?: intent.clipData?.let {
                    if (it.itemCount > 0) it.getItemAt(0).uri else null
                }
                listOfNotNull(single)
            }
            Intent.ACTION_SEND_MULTIPLE -> {
                val list = if (Build.VERSION.SDK_INT >= 33) {
                    intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
                } else {
                    @Suppress("DEPRECATION")
                    intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM)
                }
                list?.filterNotNull() ?: emptyList()
            }
            else -> emptyList()
        }
    }

    private fun resolveDisplayName(uri: Uri): String {
        try {
            contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst()) {
                    val idx = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (idx >= 0) {
                        val name = c.getString(idx)
                        if (!name.isNullOrBlank()) return name
                    }
                }
            }
        } catch (e: Exception) {
            emitRecoverableError("resolveDisplayName", e)
        }
        val tail = uri.lastPathSegment?.substringAfterLast('/')
        if (!tail.isNullOrBlank()) return tail
        val mime = contentResolver.getType(uri) ?: ""
        return if (mime.contains("pdf", ignoreCase = true)) "document.pdf" else "image.jpg"
    }

    private fun isPdfUri(uri: Uri, displayName: String): Boolean {
        val lower = displayName.lowercase()
        val mime = contentResolver.getType(uri)?.lowercase() ?: ""
        return lower.endsWith(".pdf") || mime.contains("pdf")
    }

    private fun copyUriToFile(uri: Uri, targetFile: File) {
        val tmpPart = File(cacheDir, "${targetFile.name}.tmp")
        contentResolver.openInputStream(uri)?.use { input ->
            FileOutputStream(tmpPart).use { output ->
                val buf = ByteArray(16384)
                while (true) {
                    val n = input.read(buf)
                    if (n < 0) break
                    if (n == 0) continue
                    output.write(buf, 0, n)
                }
            }
        } ?: throw IllegalStateException("Cannot open selected document stream")
        if (targetFile.exists()) targetFile.delete()
        if (!tmpPart.renameTo(targetFile)) {
            throw IllegalStateException("Failed staging temporary document")
        }
    }

    private fun readExifOrientation(file: File): Int {
        return try {
            ExifInterface(file.absolutePath).getAttributeInt(
                ExifInterface.TAG_ORIENTATION,
                ExifInterface.ORIENTATION_NORMAL,
            )
        } catch (e: Exception) {
            emitRecoverableError("readExifOrientation", e)
            ExifInterface.ORIENTATION_NORMAL
        }
    }

    private fun transcodeToPng(src: File, dst: File): Boolean {
        val decoded = BitmapFactory.decodeFile(src.absolutePath) ?: return false
        return try {
            FileOutputStream(dst).use { out ->
                decoded.compress(Bitmap.CompressFormat.PNG, 100, out)
            }
            true
        } finally {
            decoded.recycle()
        }
    }

    private fun loadUrisAsync(uris: List<Uri>, resultToComplete: MethodChannel.Result?) {
        val firstDisplay = resolveDisplayName(uris.first())
        val loadingLabel = if (uris.size > 1) "${uris.size} images" else firstDisplay
        if (resultToComplete == null) {
            emitEvent(mapOf("type" to "docLoading", "name" to loadingLabel))
        }

        docIoExecutor.execute {
            try {
                val res = if (uris.size == 1) {
                    val uri = uris.first()
                    val isPdf = isPdfUri(uri, firstDisplay)
                    val targetFile = File(cacheDir, if (isPdf) "canon_current.pdf" else "canon_current_img")
                    copyUriToFile(uri, targetFile)
                    val exif = if (isPdf) ExifInterface.ORIENTATION_NORMAL else readExifOrientation(targetFile)
                    var out = CanonCore.nativeLoadDocument(firstDisplay, targetFile.absolutePath, exif)
                    if (!isPdf && out.startsWith("err\t")) {
                        val pngFile = File(cacheDir, "canon_current_img.png")
                        if (transcodeToPng(targetFile, pngFile)) {
                            out = CanonCore.nativeLoadDocument(firstDisplay, pngFile.absolutePath, exif)
                        }
                    }
                    out
                } else {
                    val paths = mutableListOf<String>()
                    val exifs = mutableListOf<Int>()
                    for ((idx, uri) in uris.withIndex()) {
                        val dName = resolveDisplayName(uri)
                        if (isPdfUri(uri, dName)) {
                            throw IllegalStateException("Select either 1 PDF or multiple images (not mixed)")
                        }
                        val targetFile = File(cacheDir, "canon_img_$idx")
                        copyUriToFile(uri, targetFile)
                        paths.add(targetFile.absolutePath)
                        exifs.add(readExifOrientation(targetFile))
                    }
                    var out = CanonCore.nativeLoadImages(
                        loadingLabel,
                        paths.joinToString("\n"),
                        exifs.joinToString(","),
                    )
                    if (out.startsWith("err\t")) {
                        val pngPaths = paths.mapIndexed { idx, p ->
                            val src = File(p)
                            val dst = File(cacheDir, "canon_img_$idx.png")
                            if (transcodeToPng(src, dst)) dst.absolutePath else p
                        }
                        out = CanonCore.nativeLoadImages(
                            loadingLabel,
                            pngPaths.joinToString("\n"),
                            exifs.joinToString(","),
                        )
                    }
                    out
                }

                if (res.startsWith("ok\t")) {
                    val parts = res.split('\t', limit = 3)
                    val pages = parts.getOrNull(1)?.toIntOrNull() ?: 1
                    val cleanName = parts.getOrNull(2) ?: loadingLabel
                    if (resultToComplete != null) {
                        mainHandler.post {
                            resultToComplete.success(
                                mapOf("name" to cleanName, "pageCount" to pages),
                            )
                        }
                    } else {
                        emitEvent(
                            mapOf(
                                "type" to "docOpened",
                                "name" to cleanName,
                                "pageCount" to pages,
                            ),
                        )
                    }
                } else {
                    val err = res.removePrefix("err\t")
                    if (resultToComplete != null) {
                        mainHandler.post { resultToComplete.success(mapOf("error" to err)) }
                    } else {
                        emitEvent(mapOf("type" to "docOpened", "error" to err))
                    }
                }
            } catch (e: Exception) {
                val msg = e.message ?: "Failed loading document"
                if (resultToComplete != null) {
                    mainHandler.post { resultToComplete.success(mapOf("error" to msg)) }
                } else {
                    emitEvent(mapOf("type" to "docOpened", "error" to msg))
                }
            }
        }
    }
}
