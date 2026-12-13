#ifndef NEW_CCITT_G4_H
#define NEW_CCITT_G4_H

#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include "canon_huffman_tables.h"

typedef struct {
    uint8_t *buf;
    size_t max_bytes;
    size_t bit_pos;
} CanonBitWriter;

static inline int canon_put_bits(CanonBitWriter *bw, uint16_t code, int len) {
    if (len <= 0) return 1;
    size_t needed_bytes = (bw->bit_pos + (size_t)len + 7) >> 3;
    if (needed_bytes > bw->max_bytes) {
        size_t new_cap = (bw->max_bytes <= SIZE_MAX / 2) ? bw->max_bytes * 2 : needed_bytes;
        if (new_cap < needed_bytes + 65536) {
            new_cap = needed_bytes + 65536;
        }
        uint8_t *new_buf = (uint8_t *)realloc(bw->buf, new_cap);
        if (!new_buf) {
            return 0;
        }
        memset(new_buf + bw->max_bytes, 0, new_cap - bw->max_bytes);
        bw->buf = new_buf;
        bw->max_bytes = new_cap;
    }

    size_t byte_idx = bw->bit_pos >> 3;
    int shift = (int)(bw->bit_pos & 7);

    uint32_t val = (uint32_t)code << shift;
    bw->buf[byte_idx] |= (uint8_t)(val & 0xFF);

    int extra_bytes = (shift + len - 1) >> 3;
    for (int i = 0; i < extra_bytes; i++) {
        bw->buf[byte_idx + 1 + (size_t)i] |= (uint8_t)((val >> (8 * (i + 1))) & 0xFF);
    }

    bw->bit_pos += (size_t)len;
    return 1;
}

static inline int canon_put_code(CanonBitWriter *bw, int run, const struct CanonCodeLen *term_tbl, const struct CanonCodeLen *makeup_tbl) {
    while (run > 63) {
        int m = run;
        if (m > 2560) m = 2560;
        int idx = m >> 6;
        if (!canon_put_bits(bw, makeup_tbl[idx - 1].code, makeup_tbl[idx - 1].len)) {
            return 0;
        }
        run -= (idx << 6);
    }
    return canon_put_bits(bw, term_tbl[run].code, term_tbl[run].len);
}

static inline int canon_put_white(CanonBitWriter *bw, int run) {
    return canon_put_code(bw, run, canon_white_term, canon_white_makeup);
}

static inline int canon_put_black(CanonBitWriter *bw, int run) {
    return canon_put_code(bw, run, canon_black_term, canon_black_makeup);
}

static inline int canon_put_pass(CanonBitWriter *bw) {
    return canon_put_bits(bw, 0x0008, 4);
}

static inline int canon_put_horizontal(CanonBitWriter *bw) {
    return canon_put_bits(bw, 0x0004, 3);
}

static inline int canon_put_vertical(CanonBitWriter *bw, int diff) {
    static const struct CanonCodeLen v_tbl[7] = {
        { 0x0020, 7 }, /* -3: VL(3) */
        { 0x0010, 6 }, /* -2: VL(2) */
        { 0x0002, 3 }, /* -1: VL(1) */
        { 0x0001, 1 }, /*  0: V(0)  */
        { 0x0006, 3 }, /* +1: VR(1) */
        { 0x0030, 6 }, /* +2: VR(2) */
        { 0x0060, 7 }  /* +3: VR(3) */
    };
    return canon_put_bits(bw, v_tbl[diff + 3].code, v_tbl[diff + 3].len);
}

static inline int canon_put_eofb(CanonBitWriter *bw) {
    if (!canon_put_bits(bw, 0x0800, 16)) {
        return 0;
    }
    return canon_put_bits(bw, 0x0080, 8);
}

/*
 * Converts raw 1-bit scanline to run-lengths (alternating white, black, white...)
 * Returns run count, or -1 on overflow.
 */
static int canon_raw_to_run(const uint8_t *raw, int width_pixels, int max_runs, uint16_t *runs) {
    int run_count = 0;
    int rem_pixels = width_pixels;
    const uint8_t *p = raw;
    uint8_t cur_byte = *p++;
    uint8_t mask = 0x80;

    while (rem_pixels > 0) {
        /* Count White run */
        uint16_t run = 0;
        while (rem_pixels > 0) {
            if ((cur_byte & mask) == 0) {
                if (mask == 0x80 && cur_byte == 0x00 && rem_pixels >= 8) {
                    run += 8;
                    rem_pixels -= 8;
                    cur_byte = (rem_pixels > 0) ? *p++ : 0;
                    continue;
                }
                run++;
                rem_pixels--;
                mask >>= 1;
                if (mask == 0) {
                    mask = 0x80;
                    cur_byte = (rem_pixels > 0) ? *p++ : 0;
                }
            } else {
                break;
            }
        }
        runs[run_count++] = run;
        if (run_count >= max_runs) return -1;
        if (rem_pixels <= 0) break;

        /* Count Black run */
        run = 0;
        while (rem_pixels > 0) {
            if ((cur_byte & mask) != 0) {
                if (mask == 0x80 && cur_byte == 0xFF && rem_pixels >= 8) {
                    run += 8;
                    rem_pixels -= 8;
                    cur_byte = (rem_pixels > 0) ? *p++ : 0;
                    continue;
                }
                run++;
                rem_pixels--;
                mask >>= 1;
                if (mask == 0) {
                    mask = 0x80;
                    cur_byte = (rem_pixels > 0) ? *p++ : 0;
                }
            } else {
                break;
            }
        }
        runs[run_count++] = run;
        if (run_count >= max_runs) return -1;
    }
    runs[run_count] = 0xFFFF;
    return run_count;
}

static int canon_run_to_mr(CanonBitWriter *bw, int width_pixels, const uint16_t *ref_runs, const uint16_t *cur_runs) {
    int a0 = -1;
    int a0_color = 0; // white
    int a1 = *cur_runs++;
    int b1 = *ref_runs++;
    int b1_color = -1;

    for (;;) {
        // Advance b1 so b1 > a0 and b1 has opposite color to a0
        while (b1 <= a0 || b1_color == a0_color) {
            if (b1 < width_pixels) {
                b1 += *ref_runs++;
            }
            b1_color = ~b1_color;
        }

        // Compute b2
        int b2 = (b1 >= width_pixels) ? width_pixels : (b1 + *ref_runs);

        if (b2 < a1) {
            // Pass Mode
            if (!canon_put_pass(bw)) return 0;
            ref_runs++;
            b1 = b2;
            if (b1 < width_pixels) {
                b1 += *ref_runs++;
            }
            a0 = b2;
        } else {
            int diff = a1 - b1;
            if (diff >= -3 && diff <= 3) {
                // Vertical Mode
                if (!canon_put_vertical(bw, diff)) return 0;
                if (diff < 0) {
                    // Backtrack ref_runs if needed
                    int prev_b1 = b1 - *(ref_runs - 1);
                    if (a0 < prev_b1) {
                        ref_runs--;
                        b1 -= *ref_runs;
                        b1_color = ~b1_color;
                    }
                }
                a0 = a1;
                a0_color = ~a0_color;
                a1 = a0 + *cur_runs++;
                if (a0 >= width_pixels) break;
            } else {
                // Horizontal Mode
                if (!canon_put_horizontal(bw)) return 0;
                int a2 = (a1 >= width_pixels) ? width_pixels : (a1 + *cur_runs++);
                int run1 = (a0 == -1) ? a1 : (a1 - a0);
                int run2 = a2 - a1;
                if (a0_color == 0) {
                    if (!canon_put_white(bw, run1)) return 0;
                    if (!canon_put_black(bw, run2)) return 0;
                } else {
                    if (!canon_put_black(bw, run1)) return 0;
                    if (!canon_put_white(bw, run2)) return 0;
                }
                a0 = a2;
                a1 = a0 + *cur_runs++;
                if (a0 >= width_pixels) break;
            }
        }
    }
    return 1;
}

static inline uint8_t *encode_mmr_band_bounded(
    const uint8_t *bitmap,
    int width_pixels,
    int width_bytes,
    int height_lines,
    size_t max_bytes,
    int *out_len
) {
    if (!bitmap || width_pixels <= 0 || width_bytes <= 0 || height_lines <= 0 || max_bytes == 0) {
        if (out_len) *out_len = 0;
        return NULL;
    }

    size_t raw_est = ((size_t)width_bytes * (size_t)height_lines) / 2 + 65536;
    size_t initial_cap = (max_bytes != SIZE_MAX && raw_est > max_bytes + 64) ? (max_bytes + 64) : raw_est;
    CanonBitWriter bw;
    bw.buf = (uint8_t *)calloc(initial_cap, 1);
    bw.max_bytes = initial_cap;
    bw.bit_pos = 0;
    if (!bw.buf) {
        if (out_len) *out_len = 0;
        return NULL;
    }

    int max_runs = width_pixels + 4;
    uint16_t *buf0 = (uint16_t *)calloc((size_t)max_runs, sizeof(uint16_t));
    uint16_t *buf1 = (uint16_t *)calloc((size_t)max_runs, sizeof(uint16_t));
    if (!buf0 || !buf1) {
        free(buf0);
        free(buf1);
        free(bw.buf);
        if (out_len) *out_len = 0;
        return NULL;
    }

    // Initial reference line: all white
    buf0[0] = (uint16_t)width_pixels;
    buf0[1] = 0xFFFF;

    uint16_t *ref = buf0;
    uint16_t *cur = buf1;

    for (int y = 0; y < height_lines; y++) {
        const uint8_t *raw_line = bitmap + ((size_t)y * (size_t)width_bytes);
        if (canon_raw_to_run(raw_line, width_pixels, max_runs, cur) < 0 ||
            !canon_run_to_mr(&bw, width_pixels, ref, cur)) {
            free(buf0);
            free(buf1);
            free(bw.buf);
            if (out_len) *out_len = 0;
            return NULL;
        }
        if (max_bytes != SIZE_MAX && ((bw.bit_pos + 7) >> 3) > max_bytes) {
            free(buf0);
            free(buf1);
            free(bw.buf);
            if (out_len) *out_len = 0;
            return NULL;
        }

        uint16_t *tmp = ref;
        ref = cur;
        cur = tmp;
    }

    if (!canon_put_eofb(&bw)) {
        free(buf0);
        free(buf1);
        free(bw.buf);
        if (out_len) *out_len = 0;
        return NULL;
    }

    free(buf0);
    free(buf1);
    size_t final_bytes = (bw.bit_pos + 7) >> 3;
    if (max_bytes != SIZE_MAX && final_bytes > max_bytes) {
        free(bw.buf);
        if (out_len) *out_len = 0;
        return NULL;
    }
    if (out_len) {
        *out_len = (int)final_bytes;
    }
    return bw.buf;
}

static inline uint8_t *encode_mmr_page_alloc(
    const uint8_t *bitmap,
    int width_pixels,
    int width_bytes,
    int height_lines,
    int *out_len
) {
    return encode_mmr_band_bounded(bitmap, width_pixels, width_bytes, height_lines, SIZE_MAX, out_len);
}

#endif
