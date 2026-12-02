/*
 * Canon LBP-1120 / LBP-810 CAPT v1.1/1.5 Native Encoder for Android
 * Pure raster packet generator faithfully adapted from Nicolas Boichat & Rildo Pragana (capt-0.1)
 */

#include "capt_lbp1120.h"
#include <stdlib.h>
#include <string.h>

void byte_buffer_init(ByteBuffer *bb, size_t initial_cap) {
    if (initial_cap == 0) initial_cap = 65536;
    bb->data = (uint8_t *)malloc(initial_cap);
    bb->size = 0;
    bb->capacity = initial_cap;
}

int byte_buffer_append(ByteBuffer *bb, const uint8_t *bytes, size_t len) {
    if (!bb || !bytes || len == 0) return -1;
    if (len > SIZE_MAX - bb->size) return -1;
    if (bb->size + len > bb->capacity) {
        size_t needed = bb->size + len;
        size_t new_cap = (bb->capacity <= SIZE_MAX / 2) ? bb->capacity * 2 : needed;
        if (new_cap < needed) {
            new_cap = (needed <= SIZE_MAX - 65536) ? needed + 65536 : needed;
        }
        uint8_t *new_data = (uint8_t *)realloc(bb->data, new_cap);
        if (!new_data) return -1;
        bb->data = new_data;
        bb->capacity = new_cap;
    }
    memcpy(bb->data + bb->size, bytes, len);
    bb->size += len;
    return 0;
}

void byte_buffer_free(ByteBuffer *bb) {
    if (bb->data) {
        free(bb->data);
        bb->data = NULL;
    }
    bb->size = 0;
    bb->capacity = 0;
}

static int find_last_difference(const uint8_t *ptr1, const uint8_t *ptr2, int line_size) {
    int diff = -1;
    for (int i = 0; i < line_size; i++) {
        if (ptr1[i] != ptr2[i]) {
            diff = i;
        }
    }
    return diff;
}

uint8_t* capt_encode_page_lbp1120(
    const uint8_t *mono_bitmap,
    int width_bytes,
    int height_lines,
    int page_num,
    int paper_type,
    size_t *out_size
) {
    (void)page_num;
    (void)paper_type;

    if (!mono_bitmap || width_bytes <= 0 || height_lines <= 0) {
        if (out_size) *out_size = 0;
        return NULL;
    }

    ByteBuffer stream;
    byte_buffer_init(&stream, 512 * 1024);

    int line_bytes = (width_bytes > CAPT_LINE_BYTES) ? width_bytes : CAPT_LINE_BYTES;
    int total_lines = height_lines;

    uint8_t *pline = (uint8_t *)calloc(line_bytes, 1);
    uint8_t *cline = (uint8_t *)calloc(line_bytes, 1);
    size_t band_cap = 128 * 1024;
    uint8_t *band  = (uint8_t *)malloc(band_cap);

    ByteBuffer curr_pkt;
    byte_buffer_init(&curr_pkt, 65536);

    if (!stream.data || !pline || !cline || !band || !curr_pkt.data) {
        goto cleanup_fail;
    }
    uint8_t pkt_hdr[4] = {0xa0, 0xc0, 0x00, 0x00};
    if (byte_buffer_append(&curr_pkt, pkt_hdr, 4) != 0) {
        goto cleanup_fail;
    }

    int linecnt = 0;

    /* Center-alignment offset: LBP-1120 tray is center-fed.
     * When paper width is less than standard CAPT raster width (592 bytes / A4),
     * center the active content so both left and right margins print symmetrically! */
    int x_offset = 0;
    if (width_bytes < line_bytes) {
        x_offset = (line_bytes - width_bytes) / 2;
    }

    /* First line setup */
    memset(cline, 0, line_bytes);
    if (total_lines > 0) {
        memcpy(cline + x_offset, mono_bitmap, width_bytes);
    }
    int diff = line_bytes; /* First line must be fully sent */

    while (linecnt < total_lines) {
        int bsize = 0;
        band[bsize++] = 0x40; /* Start of band */

        int cnt;
        if ((total_lines - linecnt) > CAPT_ROWS_PER_BAND) {
            cnt = CAPT_ROWS_PER_BAND;
        } else {
            cnt = total_lines - linecnt;
        }

        while (1) {
            /* Guard against band buffer overflow on pathological dithered pages */
            if (bsize + (diff * 3) + 64 > (int)band_cap) {
                size_t new_cap = band_cap * 2 + 65536;
                uint8_t *reband = (uint8_t *)realloc(band, new_cap);
                if (!reband) {
                    goto cleanup_fail;
                }
                band = reband;
                band_cap = new_cap;
            }

            int rep = 0;
            int state = 0;
            for (int lpos = 0; lpos < diff; lpos++) {
                if ((lpos + 1 < diff) && (cline[lpos] == cline[lpos + 1])) {
                    if (state == -1) {
                        if (rep == 255) {
                            band[bsize++] = (uint8_t)(0xa0 | (rep >> 3));
                            band[bsize++] = (uint8_t)(0x80 | ((rep & 0x07) << 3));
                            band[bsize++] = cline[lpos];
                            rep = 0;
                            state = 0;
                        } else {
                            rep++;
                        }
                    } else {
                        state = -1;
                        rep = 2;
                    }
                } else { // lpos and lpos+1 differ
                    if (state == 0) {
                        rep = 1;
                        const uint8_t *c = &(cline[lpos]);
                        while (rep < 255) {
                            if (lpos + rep + 2 >= diff) {
                                rep += diff - (lpos + rep);
                                break;
                            } else if ((c[rep] != c[rep + 1]) || (c[rep + 1] != c[rep + 2])) {
                                rep++;
                            } else {
                                break;
                            }
                        }
                        if (rep > 255) rep = 255;
                        lpos += rep - 1;

                        if (rep < 8) {
                            band[bsize++] = (uint8_t)(rep << 3);
                        } else {
                            band[bsize++] = (uint8_t)(0xa0 | (rep >> 3));
                            band[bsize++] = (uint8_t)(0xc0 | ((rep & 0x07) << 3));
                        }
                        memcpy(band + bsize, c, rep);
                        bsize += rep;
                        rep = 0;
                    } else { // state == -1
                        if (rep < 8) {
                            if ((lpos + 1 < diff) && ((lpos + 2 >= diff) || (cline[lpos + 1] != cline[lpos + 2]))) {
                                band[bsize++] = (uint8_t)(0xc1 | (rep << 3));
                                band[bsize++] = cline[lpos];
                                band[bsize++] = cline[lpos + 1];
                                lpos++;
                            } else {
                                band[bsize++] = (uint8_t)(0x40 | (rep << 3));
                                band[bsize++] = cline[lpos];
                            }
                        } else { // rep >= 8
                            if ((lpos + 1 < diff) && ((lpos + 2 >= diff) || (cline[lpos + 1] != cline[lpos + 2]))) {
                                if ((lpos + 2 < diff) && ((lpos + 3 >= diff) || (cline[lpos + 2] != cline[lpos + 3]))) {
                                    band[bsize++] = (uint8_t)(0xa0 | (rep >> 3));
                                    band[bsize++] = (uint8_t)(0x02 | ((rep & 0x07) << 3));
                                    band[bsize++] = cline[lpos];
                                    band[bsize++] = cline[lpos + 1];
                                    band[bsize++] = cline[lpos + 2];
                                    lpos += 2;
                                } else {
                                    band[bsize++] = (uint8_t)(0xa0 | (rep >> 3));
                                    band[bsize++] = (uint8_t)(0x01 | ((rep & 0x07) << 3));
                                    band[bsize++] = cline[lpos];
                                    band[bsize++] = cline[lpos + 1];
                                    lpos++;
                                }
                            } else {
                                band[bsize++] = (uint8_t)(0xa0 | (rep >> 3));
                                band[bsize++] = (uint8_t)(0x80 | ((rep & 0x07) << 3));
                                band[bsize++] = cline[lpos];
                            }
                        }
                        state = 0;
                    }
                }
            } // for lpos

            if (diff < line_bytes) {
                band[bsize++] = 0x41;
            }

            linecnt++;
            uint8_t *tmp = pline;
            pline = cline;
            cline = tmp;
            memset(cline, 0, line_bytes);
            if (linecnt < total_lines) {
                memcpy(cline + x_offset, mono_bitmap + ((size_t)linecnt * (size_t)width_bytes), width_bytes);
            }

            cnt--;
            /* Close the band once cnt rows are encoded or before a high-entropy dithered band
             * could exceed the 32KB packet / 64KB CAPT length limit. */
            if (cnt > 0 && bsize < 30000) {
                diff = find_last_difference(cline, pline, line_bytes) + 1;
            } else {
                diff = line_bytes;
                break;
            }
        } // while(1)

        band[bsize++] = 0x40; /* End of band */

        /* Chunk packets at ~32KB to safely fit inside LBP-1120's 64KB hardware FIFO */
        if (curr_pkt.size + bsize > 32768) {
            uint16_t sz = (uint16_t)curr_pkt.size;
            curr_pkt.data[2] = (uint8_t)(sz & 0xFF);
            curr_pkt.data[3] = (uint8_t)((sz >> 8) & 0xFF);
            if (byte_buffer_append(&stream, curr_pkt.data, curr_pkt.size) != 0) {
                goto cleanup_fail;
            }

            curr_pkt.size = 0;
            if (byte_buffer_append(&curr_pkt, pkt_hdr, 4) != 0) {
                goto cleanup_fail;
            }
        }

        if (curr_pkt.size + bsize > 65534) {
            goto cleanup_fail;
        }

        if (byte_buffer_append(&curr_pkt, band, bsize) != 0) {
            goto cleanup_fail;
        }
    } // while linecnt < total_lines

    /* Final packet flush with 0x42 */
    uint8_t end_m = 0x42;
    if (byte_buffer_append(&curr_pkt, &end_m, 1) != 0) {
        goto cleanup_fail;
    }
    uint16_t final_sz = (uint16_t)curr_pkt.size;
    curr_pkt.data[2] = (uint8_t)(final_sz & 0xFF);
    curr_pkt.data[3] = (uint8_t)((final_sz >> 8) & 0xFF);
    if (byte_buffer_append(&stream, curr_pkt.data, curr_pkt.size) != 0) {
        goto cleanup_fail;
    }

    free(pline);
    free(cline);
    free(band);
    byte_buffer_free(&curr_pkt);

    if (out_size) {
        *out_size = stream.size;
    }
    return stream.data;

cleanup_fail:
    free(pline);
    free(cline);
    free(band);
    byte_buffer_free(&curr_pkt);
    byte_buffer_free(&stream);
    if (out_size) *out_size = 0;
    return NULL;
}
