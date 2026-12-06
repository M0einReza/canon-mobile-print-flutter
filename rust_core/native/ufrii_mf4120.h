/*
 * Canon MF4120 (MF4100 Series) UFR II LT Native Encoder for Android
 */

#ifndef UFRII_MF4120_H
#define UFRII_MF4120_H

#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/*
 * Encodes a single 1-bit monochrome page bitmap into raw CCITT G4 MMR bytes.
 * Caller must free() the returned buffer.
 */
uint8_t* ufrii_encode_mmr_page(
    const uint8_t *bitmap,
    int width_bytes,
    int height_lines,
    int *out_len
);

/*
 * Encodes a single 1-bit monochrome page bitmap into 256-line BDL band packets
 * (MMR with automatic raw fallback per band, skipping all-white bands).
 * Caller must free() the returned buffer.
 */
uint8_t* ufrii_encode_page_bands(
    const uint8_t *bitmap,
    int width_bytes,
    int height_lines,
    size_t *out_size
);

/*
 * Assembles a single UFR II LT CPCA job stream from pre-encoded per-page BDL band streams.
 * Automatically appends a blank duplex pad page when duplex is enabled on an odd page count.
 * Does not free caller-owned page_streams entries. Caller must free() the returned buffer.
 */
uint8_t* ufrii_build_job_from_page_streams(
    const uint8_t **page_streams,
    const size_t *page_lens,
    int num_pages,
    int width_bytes,
    int height_lines,
    int paper_type,
    int duplex_mode, /* 0: OFF, 1: LONG_EDGE, 2: SHORT_EDGE */
    size_t *out_size
);

/*
 * Assembles a single UFR II LT CPCA job stream from pre-encoded MMR page buffers.
 * Automatically appends a blank duplex pad page when duplex is enabled on an odd page count.
 * Does not free caller-owned mmr_pages entries. Caller must free() the returned buffer.
 */
uint8_t* ufrii_build_job_from_mmr(
    const uint8_t **mmr_pages,
    const int *mmr_lens,
    int num_pages,
    int width_bytes,
    int height_lines,
    int paper_type,
    int duplex_mode, /* 0: OFF, 1: LONG_EDGE, 2: SHORT_EDGE */
    size_t *out_size
);

/*
 * Encodes multiple 1-bit monochrome page bitmaps into a single UFR II LT CPCA job stream.
 * Supports Simplex, Duplex Long Edge, and Duplex Short Edge.
 */
uint8_t* ufrii_encode_job_mf4120(
    const uint8_t **page_bitmaps,
    int num_pages,
    int width_bytes,
    int height_lines,
    int paper_type, /* 0: A4, 1: Letter, 2: Legal, 3: Executive, 4: B5, 5: A5, 6: Envelope */
    int duplex_mode, /* 0: OFF, 1: LONG_EDGE, 2: SHORT_EDGE */
    size_t *out_size
);

#ifdef __cplusplus
}
#endif

#endif /* UFRII_MF4120_H */
