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
