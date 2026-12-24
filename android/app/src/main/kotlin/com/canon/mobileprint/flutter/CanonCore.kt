package com.canon.mobileprint.flutter

import android.content.Context

object CanonCore {
    init {
        System.loadLibrary("canon_core")
    }

    interface PrintProgressCallback {
        fun onProgress(pct: Int, message: String)
    }

    external fun nativeInit(context: Context)
    external fun nativeCleanupCache()
    external fun nativeClearDocument()
    external fun nativeScanPrinters(): String
    external fun nativeRequestPermission(deviceId: Int): Boolean
    external fun nativeCheckPrinterStatus(deviceId: Int, modelIdx: Int): String
    external fun nativeLoadDocument(name: String, path: String, exifOrientation: Int): String
    external fun nativeLoadImages(name: String, pathsNl: String, exifsCsv: String): String
    external fun nativeValidatePageRange(rangeStr: String, maxPages: Int): String

    external fun nativeRenderPreviewPng(
        sheetStartPage: Int,
        modelIdx: Int,
        paperIdx: Int,
        scaleIdx: Int,
        orientIdx: Int,
        marginIdx: Int,
        qualityIdx: Int,
        darkness: Int,
        envelopeSizeIdx: Int,
        tonerSave: Boolean,
        nupCount: Int,
        cropL: Float,
        cropT: Float,
        cropR: Float,
        cropB: Float,
        useLoadedDoc: Boolean,
    ): ByteArray?

    external fun nativeStartPrintJob(
        deviceId: Int,
        copies: Int,
        rangeStr: String,
        pageOrderIdx: Int,
        duplexIdx: Int,
        modelIdx: Int,
        paperIdx: Int,
        scaleIdx: Int,
        orientIdx: Int,
        marginIdx: Int,
        qualityIdx: Int,
        darkness: Int,
        envelopeSizeIdx: Int,
        tonerSave: Boolean,
        nupCount: Int,
        cropL: Float,
        cropT: Float,
        cropR: Float,
        cropB: Float,
        useLoadedDoc: Boolean,
        progressCallback: PrintProgressCallback,
    ): String?

    external fun nativeCancelAppPrint()
    external fun nativeGetPrintLogs(): String
    external fun nativeClearPrintLogs()
}
