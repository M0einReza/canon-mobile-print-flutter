package com.canon.mobileprint.flutter

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.hardware.usb.UsbConstants
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbManager
import android.os.Build
import android.print.PrintAttributes
import android.print.PrinterCapabilitiesInfo
import android.print.PrinterId
import android.print.PrinterInfo
import android.printservice.PrintJob
import android.printservice.PrintService
import android.printservice.PrinterDiscoverySession
import org.json.JSONObject
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.util.concurrent.Executors

class CanonPrintService : PrintService() {
    companion object {
        init {
            System.loadLibrary("canon_core")
        }

        private val MEDIA_EXECUTIVE =
            PrintAttributes.MediaSize("NA_EXECUTIVE", "Executive", 7250, 10500)

        @JvmStatic
        external fun nativePrintPdf(
            context: Context,
            pdfPath: String,
            deviceId: Int,
            paperId: Int,
            duplexMode: Int,
            copies: Int,
            scaleIdx: Int,
            orientIdx: Int,
            marginIdx: Int,
            qualityIdx: Int,
            darkness: Int,
        ): String?

        @JvmStatic
        external fun nativeCancelPrint()

        private fun isCanonOrPrinter(d: UsbDevice): Boolean {
            if (d.vendorId == 0x04A9) return true
            for (i in 0 until d.interfaceCount) {
                if (d.getInterface(i).interfaceClass == UsbConstants.USB_CLASS_PRINTER) {
                    return true
                }
            }
            return false
        }

        private fun isMf4120(d: UsbDevice): Boolean {
            val prod = d.productName?.lowercase() ?: ""
            val pid = d.productId
            return prod.contains("4120") || prod.contains("mf41") || prod.contains("4100") || pid == 0x26a3
        }
    }

    private val executor = Executors.newSingleThreadExecutor()

    private fun printerIdFor(d: UsbDevice): PrinterId {
        val id = "canon-${d.vendorId.toUInt().toString(16)}-${d.productId.toUInt().toString(16)}-${d.deviceName}"
        return generatePrinterId(id)
    }

    private fun buildPrinterInfo(d: UsbDevice): PrinterInfo {
        val pid = printerIdFor(d)
        val mf = isMf4120(d)
        val name = if (mf) {
            "Canon i-SENSYS MF4120 (UFR II LT)"
        } else {
            "Canon Laser Shot LBP-1120 (CAPT)"
        }

        val caps = PrinterCapabilitiesInfo.Builder(pid)
            .addMediaSize(PrintAttributes.MediaSize.ISO_A4, true)
            .addMediaSize(PrintAttributes.MediaSize.NA_LETTER, false)
            .addMediaSize(PrintAttributes.MediaSize.NA_LEGAL, false)
            .addMediaSize(MEDIA_EXECUTIVE, false)
            .addMediaSize(PrintAttributes.MediaSize.ISO_B5, false)
            .addMediaSize(PrintAttributes.MediaSize.ISO_A5, false)
            .addMediaSize(PrintAttributes.MediaSize.NA_MONARCH, false)
            .addResolution(
                PrintAttributes.Resolution("600dpi", "600 DPI", 600, 600),
                true,
            )
            .setColorModes(
                PrintAttributes.COLOR_MODE_MONOCHROME,
                PrintAttributes.COLOR_MODE_MONOCHROME,
            )

        if (mf) {
            caps.setDuplexModes(
                PrintAttributes.DUPLEX_MODE_NONE or
                    PrintAttributes.DUPLEX_MODE_LONG_EDGE or
                    PrintAttributes.DUPLEX_MODE_SHORT_EDGE,
                PrintAttributes.DUPLEX_MODE_NONE,
            )
        }

        return PrinterInfo.Builder(pid, name, PrinterInfo.STATUS_IDLE)
            .setDescription("Connected via USB OTG")
            .setCapabilities(caps.build())
            .build()
    }

    override fun onCreatePrinterDiscoverySession(): PrinterDiscoverySession {
        return object : PrinterDiscoverySession() {
            private var usbReceiver: BroadcastReceiver? = null

            private fun refreshPrinters(filterIds: Set<PrinterId>? = null) {
                if (isDestroyed) return
                val usb = getSystemService(Context.USB_SERVICE) as? UsbManager ?: return
                val connectedById = LinkedHashMap<PrinterId, UsbDevice>()
                for (d in usb.deviceList.values) {
                    if (!isCanonOrPrinter(d)) continue
                    connectedById[printerIdFor(d)] = d
                }

                if (filterIds == null) {
                    val staleIds = printers.map { it.id }.filter { it !in connectedById }
                    if (staleIds.isNotEmpty()) {
                        removePrinters(staleIds)
                    }
                    val infos = connectedById.values.map(::buildPrinterInfo)
                    if (infos.isNotEmpty()) {
                        addPrinters(infos)
                    }
                } else {
                    val missingIds = filterIds.filter { it !in connectedById }
                    if (missingIds.isNotEmpty()) {
                        removePrinters(missingIds)
                    }
                    val infos = filterIds.mapNotNull { id ->
                        connectedById[id]?.let(::buildPrinterInfo)
                    }
                    if (infos.isNotEmpty()) {
                        addPrinters(infos)
                    }
                }
            }

            private fun registerUsbReceiver() {
                if (usbReceiver != null) return
                val filter = IntentFilter().apply {
                    addAction(UsbManager.ACTION_USB_DEVICE_ATTACHED)
                    addAction(UsbManager.ACTION_USB_DEVICE_DETACHED)
                }
                val receiver = object : BroadcastReceiver() {
                    override fun onReceive(context: Context?, intent: Intent?) {
                        refreshPrinters()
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

            private fun unregisterUsbReceiver() {
                val receiver = usbReceiver ?: return
                usbReceiver = null
                try {
                    unregisterReceiver(receiver)
                } catch (_: Exception) {
                }
            }

            override fun onStartPrinterDiscovery(priorityList: List<PrinterId>) {
                registerUsbReceiver()
                refreshPrinters()
            }

            override fun onStopPrinterDiscovery() {
                unregisterUsbReceiver()
            }

            override fun onValidatePrinters(printerIds: List<PrinterId>) {
                refreshPrinters(printerIds.toSet())
            }

            override fun onStartPrinterStateTracking(printerId: PrinterId) {
                refreshPrinters(setOf(printerId))
            }

            override fun onStopPrinterStateTracking(printerId: PrinterId) {}

            override fun onDestroy() {
                unregisterUsbReceiver()
            }
        }
    }

    override fun onRequestCancelPrintJob(printJob: PrintJob) {
        nativeCancelPrint()
        printJob.cancel()
    }

    private fun resolveSelectedDeviceId(targetId: PrinterId?): Int {
        if (targetId == null) return -1
        val usb = getSystemService(Context.USB_SERVICE) as? UsbManager ?: return -1
        for (d in usb.deviceList.values) {
            if (!isCanonOrPrinter(d)) continue
            if (printerIdFor(d) == targetId) {
                return d.deviceId
            }
        }
        return -1
    }

    override fun onPrintJobQueued(printJob: PrintJob) {
        if (!printJob.isQueued) return
        printJob.start()

        val pfd = printJob.document.data
        if (pfd == null) {
            printJob.fail("No document data available.")
            return
        }

        val attrs = printJob.info.attributes
        val paperId = when (attrs.mediaSize?.id) {
            PrintAttributes.MediaSize.NA_LETTER.id -> 1
            PrintAttributes.MediaSize.NA_LEGAL.id -> 2
            MEDIA_EXECUTIVE.id -> 3
            PrintAttributes.MediaSize.ISO_B5.id, PrintAttributes.MediaSize.JIS_B5.id -> 4
            PrintAttributes.MediaSize.ISO_A5.id -> 5
            PrintAttributes.MediaSize.NA_MONARCH.id -> 6
            else -> 0
        }

        val duplexMode = when (attrs.duplexMode) {
            PrintAttributes.DUPLEX_MODE_LONG_EDGE -> 1
            PrintAttributes.DUPLEX_MODE_SHORT_EDGE -> 2
            else -> 0
        }
        val copies = printJob.info.copies.coerceAtLeast(1)
        val selectedDeviceId = resolveSelectedDeviceId(printJob.info.printerId)
        if (selectedDeviceId < 0) {
            // Never fall back to another device: the user picked this job
            // from the printer list, and printing it elsewhere would be a
            // silent data leak.
            printJob.fail("Selected USB printer is no longer available")
            return
        }

        executor.submit {
            if (printJob.isCancelled) {
                try {
                    pfd.close()
                } catch (_: Exception) {
                }
                return@submit
            }
            val tmpPdf = File(cacheDir, "print_service_job.pdf")
            try {
                try {
                    FileInputStream(pfd.fileDescriptor).use { input ->
                        FileOutputStream(tmpPdf).use { output ->
                            val buf = ByteArray(16384)
                            while (true) {
                                val n = input.read(buf)
                                if (n <= 0) break
                                output.write(buf, 0, n)
                            }
                        }
                    }
                } catch (e: Exception) {
                    printJob.fail("Failed reading print document: ${e.message}")
                    return@submit
                } finally {
                    try {
                        pfd.close()
                    } catch (_: Exception) {
                    }
                }

                val prefsJson = getSharedPreferences("canon_prefs", Context.MODE_PRIVATE)
                    .getString("settings_json", "") ?: ""
                var scaleIdx = 0
                var orientIdx = 0
                var marginIdx = 0
                var qualityIdx = 0
                var darkness = 5
                if (prefsJson.isNotBlank()) {
                    try {
                        val obj = JSONObject(prefsJson)
                        scaleIdx = obj.optInt("scale", 0)
                        orientIdx = obj.optInt("orientation", 0)
                        marginIdx = obj.optInt("margins", 0)
                        qualityIdx = obj.optInt("quality", 0)
                        darkness = obj.optInt("darkness", 5).coerceIn(1, 9)
                    } catch (_: Exception) {
                    }
                }

                val err = nativePrintPdf(
                    this@CanonPrintService,
                    tmpPdf.absolutePath,
                    selectedDeviceId,
                    paperId,
                    duplexMode,
                    copies,
                    scaleIdx,
                    orientIdx,
                    marginIdx,
                    qualityIdx,
                    darkness,
                )
                if (printJob.isCancelled) return@submit
                if (err == null) {
                    printJob.complete()
                } else {
                    printJob.fail(err)
                }
            } finally {
                tmpPdf.delete()
            }
        }
    }

    override fun onDestroy() {
        super.onDestroy()
        executor.shutdownNow()
    }
}
