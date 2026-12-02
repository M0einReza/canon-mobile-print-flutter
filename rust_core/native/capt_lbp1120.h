/*
 * Canon LBP-1120 / LBP-810 CAPT v1.1/1.5 Native Encoder for Android
 * Reconstructed and optimized for mobile memory & USB OTG streaming
 */

#ifndef CAPT_LBP1120_H
#define CAPT_LBP1120_H

#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

#define CAPT_LINE_BYTES    592   /* 592 bytes * 8 = 4736 pixels (600 DPI A4) */
#define CAPT_PAGE_LINES    6968  /* 600 DPI standard height */
#define CAPT_ROWS_PER_BAND 104

typedef struct {
    uint8_t *data;
    size_t size;
    size_t capacity;
} ByteBuffer;

void byte_buffer_init(ByteBuffer *bb, size_t initial_cap);
int byte_buffer_append(ByteBuffer *bb, const uint8_t *bytes, size_t len);
void byte_buffer_free(ByteBuffer *bb);

/*
 * Encodes a 1-bit monochrome bitmap into full CAPT packet stream for Canon LBP-1120
 * mono_bitmap: width must be aligned to bytes (e.g. 592 bytes wide)
 * page_num: 0-indexed page number
 */
uint8_t* capt_encode_page_lbp1120(
    const uint8_t *mono_bitmap,
    int width_bytes,
    int height_lines,
    int page_num,
    int paper_type, /* 0: A4, 1: Letter */
    size_t *out_size
);

#ifdef __cplusplus
}
#endif

#endif /* CAPT_LBP1120_H */
