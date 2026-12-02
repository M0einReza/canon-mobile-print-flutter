/*
 * Canon MF4120 (MF4100 Series) CPCA + LIPSLX / UFR II LT Native Driver for Android
 * Verified working on physical hardware!
 * Supports Simplex & Duplex (Long Edge & Short Edge) multi-page jobs.
 */

#include "ufrii_mf4120.h"
#include "ccitt_g4.h"
#include <stdlib.h>
#include <string.h>
#include <stdio.h>

// CPCA Header packets 0 to 14
static const uint8_t pkt_0[] = { 0xcd, 0xca, 0x10, 0x00, 0x00, 0x6b, 0x00, 0x01, 0x00, 0x35, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x06, 0x00, 0xf0, 0x00, 0x01, 0x01, 0x01, 0x30, 0x00, 0x03, 0x03, 0x00, 0x00, 0x00, 0x0d, 0x00, 0x01, 0x04, 0x00, 0x04, 0x00, 0x07, 0x00, 0x03, 0x04, 0x6a, 0x6f, 0x62, 0x31, 0x01, 0x17, 0x00, 0x07, 0x00, 0x03, 0x04, 0x6a, 0x6f, 0x62, 0x31, 0x00, 0x06, 0x00, 0x08, 0x00, 0x03, 0x05, 0x70, 0x72, 0x69, 0x6e, 0x74 };
static const uint8_t pkt_1[] = { 0xcd, 0xca, 0x10, 0x00, 0x00, 0x14, 0x00, 0x01, 0x00, 0x04, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00 };
static const uint8_t pkt_2[] = { 0xcd, 0xca, 0x10, 0x00, 0x00, 0x15, 0x00, 0x01, 0x00, 0x04, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x07, 0xd7, 0x00, 0x01 };
static const uint8_t pkt_3[] = { 0xcd, 0xca, 0x10, 0x00, 0x00, 0x15, 0x00, 0x01, 0x00, 0x07, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x07, 0xd9, 17, 0x00, 0x00, 0x00, 0x00 };
static const uint8_t pkt_4[] = { 0xcd, 0xca, 0x10, 0x00, 0x00, 0x15, 0x00, 0x01, 0x00, 0x03, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x07, 0xd8, 0x0f };
static const uint8_t pkt_5[] = { 0xcd, 0xca, 0x10, 0x00, 0x00, 0x17, 0x00, 0x01, 0x00, 0x04, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00 };
static const uint8_t pkt_6[] = { 0xcd, 0xca, 0x10, 0x00, 0x00, 0x18, 0x00, 0x01, 0x00, 0x05, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x2e, 0x83, 0x00, 0x00 };
static const uint8_t pkt_7[] = { 0xcd, 0xca, 0x10, 0x00, 0x00, 0x18, 0x00, 0x01, 0x00, 0x04, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x07, 0xd7, 0x00, 0x01 };
static const uint8_t pkt_10[] = { 0xcd, 0xca, 0x10, 0x00, 0x00, 0x18, 0x00, 0x01, 0x00, 0x03, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x08, 0x90, 0x03 };
static const uint8_t pkt_11[] = { 0xcd, 0xca, 0x10, 0x00, 0x00, 0x18, 0x00, 0x01, 0x00, 0x06, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x07, 0xe1, 0x00, 0x00, 0x00, 0x00 };
static const uint8_t pkt_12[] = { 0xcd, 0xca, 0x10, 0x00, 0x00, 0x18, 0x00, 0x01, 0x00, 0x06, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x08, 0x6e, 0x01, 0x0b, 0x00, 0x00 };
static const uint8_t pkt_13[] = { 0xcd, 0xca, 0x10, 0x00, 0x00, 0x18, 0x00, 0x01, 0x00, 0x07, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3a, 0x06, 0x00, 0x00, 0x00, 0x00 };
static const uint8_t pkt_14[] = { 0xcd, 0xca, 0x10, 0x00, 0x00, 0x18, 0x00, 0x01, 0x00, 0x0f, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x07, 0xed, 0xfe, 0xfe, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03 };

// Trailer packets
static const uint8_t pkt_trailer_1[] = { 0xcd, 0xca, 0x10, 0x00, 0x00, 0x1a, 0x00, 0x01, 0x00, 0x04, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x13, 0x12, 0x11 };
static const uint8_t pkt_trailer_2[] = { 0xcd, 0xca, 0x10, 0x00, 0x00, 0x19, 0x00, 0x01, 0x00, 0x00, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00 };
static const uint8_t pkt_trailer_3[] = { 0xcd, 0xca, 0x10, 0x00, 0x00, 0x16, 0x00, 0x01, 0x00, 0x00, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00 };
static const uint8_t pkt_trailer_4[] = { 0xcd, 0xca, 0x10, 0x00, 0x00, 0x13, 0x00, 0x01, 0x00, 0x01, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00 };

struct PaperProfile {
    uint8_t cpca_code;
    uint8_t bdl_code;
    uint16_t area_w;
    uint16_t area_h;
};

// Paper types indexed by PaperFormat.id:
// 0: A4, 1: LETTER, 2: LEGAL, 3: EXECUTIVE, 4: B5, 5: A5, 6: ENVELOPE
static const struct PaperProfile paper_profiles[] = {
    { 0x02, 0x00, 4992, 7016 }, // 0: A4
    { 0x0d, 0x64, 5120, 6600 }, // 1: LETTER
    { 0x0c, 0x66, 5120, 8400 }, // 2: LEGAL
    { 0x0a, 0x65, 4352, 6300 }, // 3: EXECUTIVE
    { 0x07, 0x0b, 4320, 6071 }, // 4: B5
    { 0x03, 0x02, 3520, 4961 }, // 5: A5
    { 0x22, 0x22, 3000, 5200 }, // 6: ENVELOPE
};

typedef struct {
    uint8_t *data;
    size_t size;
    size_t cap;
    int failed;
} StreamBuf;

static void sb_write(StreamBuf *b, const void *p, size_t n) {
    if (b->failed || !p || n == 0) return;
    if (b->size + n > b->cap) {
        size_t new_cap = (b->size + n) * 2 + 65536;
        uint8_t *new_data = (uint8_t *)realloc(b->data, new_cap);
        if (!new_data) {
            free(b->data);
            b->data = NULL;
            b->size = 0;
            b->cap = 0;
            b->failed = 1;
            return;
        }
        b->data = new_data;
        b->cap = new_cap;
    }
    memcpy(b->data + b->size, p, n);
    b->size += n;
}

static void sb_append_data_chunks(StreamBuf *b, const uint8_t *mmr_data, uint32_t mmr_len) {
    uint32_t rem = mmr_len;
    uint32_t sent = 0;
    while (rem > 0) {
        uint32_t chunk = (rem > 65000) ? 65000 : rem;
        uint16_t plen = (uint16_t)(chunk + 1);
        uint8_t hdr[20] = {
            0xcd, 0xca, 0x10, 0x02, 0x00, 0x1a, 0x00, 0x01,
            (uint8_t)((plen >> 8) & 0xff), (uint8_t)(plen & 0xff),
            0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00
        };
        sb_write(b, hdr, 20);
        uint8_t marker = 0x01;
        sb_write(b, &marker, 1);
        sb_write(b, mmr_data + sent, chunk);
        sent += chunk;
        rem -= chunk;
    }
}

static int append_bdl_image_body(
    uint8_t *buf,
    int idx,
    struct PaperProfile profile,
    int width_pixels,
    int height_lines,
    uint32_t mmr_len
) {
    uint8_t body[] = {
        0xe7, 0x85,
        (uint8_t)((profile.area_w >> 8) & 0xff), (uint8_t)(profile.area_w & 0xff),
        (uint8_t)((profile.area_h >> 8) & 0xff), (uint8_t)(profile.area_h & 0xff),
        0xde, 0x80, 0x00, 0xc8, 0x00, 0xca, 0xa1, 0x00, 0x00, 0xcb, 0x00,
        0x61, 0xe6, 0x80, 0x01, 0xe5, 0x00,
        0x62, /* Transfer Image */
        0xe3, 0x85,
        (uint8_t)((width_pixels >> 8) & 0xff), (uint8_t)(width_pixels & 0xff),
        (uint8_t)((height_lines >> 8) & 0xff), (uint8_t)(height_lines & 0xff),
        0xe8, 0xa5, 0x00, 0x00, 0x00, 0x00, /* X=0, Y=0 */
        0xe1, 0x04                         /* depth=4 (MMR) */
    };
    memcpy(buf + idx, body, sizeof(body));
    idx += (int)sizeof(body);

    if (mmr_len <= 0xFFFF) {
        buf[idx++] = 0xd7;
        buf[idx++] = 0xa4;
        buf[idx++] = (uint8_t)((mmr_len >> 8) & 0xff);
        buf[idx++] = (uint8_t)(mmr_len & 0xff);
        buf[idx++] = 0x9d;
        buf[idx++] = (uint8_t)((mmr_len >> 8) & 0xff);
        buf[idx++] = (uint8_t)(mmr_len & 0xff);
    } else {
        buf[idx++] = 0xd7;
        buf[idx++] = 0xa8;
        buf[idx++] = (uint8_t)((mmr_len >> 24) & 0xff);
        buf[idx++] = (uint8_t)((mmr_len >> 16) & 0xff);
        buf[idx++] = (uint8_t)((mmr_len >> 8) & 0xff);
        buf[idx++] = (uint8_t)(mmr_len & 0xff);
        buf[idx++] = 0x9e;
        buf[idx++] = (uint8_t)((mmr_len >> 24) & 0xff);
        buf[idx++] = (uint8_t)((mmr_len >> 16) & 0xff);
        buf[idx++] = (uint8_t)((mmr_len >> 8) & 0xff);
        buf[idx++] = (uint8_t)(mmr_len & 0xff);
    }
    return idx;
}

static void write_bdl_page(
    StreamBuf *b,
    const uint8_t *bdl,
    int bdl_len,
    const uint8_t *mmr_data,
    uint32_t mmr_len
) {
    uint8_t hdr[20] = {
        0xcd, 0xca, 0x10, 0x02, 0x00, 0x1a, 0x00, 0x01,
        (uint8_t)((bdl_len >> 8) & 0xff), (uint8_t)(bdl_len & 0xff),
        0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00
    };
    sb_write(b, hdr, 20);
    sb_write(b, bdl, (size_t)bdl_len);
    sb_append_data_chunks(b, mmr_data, mmr_len);
}

uint8_t* ufrii_encode_job_mf4120(
    const uint8_t **page_bitmaps,
    int num_pages,
    int width_bytes,
    int height_lines,
    int paper_type,
    int duplex_mode, /* 0: OFF, 1: LONG_EDGE, 2: SHORT_EDGE */
    size_t *out_size
) {
    if (!page_bitmaps || num_pages <= 0 || width_bytes <= 0 || height_lines <= 0) {
        if (out_size) *out_size = 0;
        return NULL;
    }

    struct PaperProfile profile;
    if (paper_type >= 0 && paper_type <= 6) {
        profile = paper_profiles[paper_type];
    } else {
        profile = paper_profiles[0]; // fallback A4
    }

    // Hardware constraint: Duplex is only physically supported on A4 (0), Letter (1), Legal (2)
    if (paper_type != 0 && paper_type != 1 && paper_type != 2) {
        duplex_mode = 0;
    }

    int width_pixels = width_bytes * 8;

    int total_job_pages = num_pages;
    int add_duplex_pad = (duplex_mode > 0 && (num_pages % 2 != 0)) ? 1 : 0;
    if (add_duplex_pad) {
        total_job_pages = num_pages + 1; // Append blank back page so duplexer flips & ejects cleanly
    }

    uint8_t **mmr_pages = (uint8_t **)calloc((size_t)total_job_pages, sizeof(uint8_t *));
    int *mmr_lens = (int *)calloc((size_t)total_job_pages, sizeof(int));
    if (!mmr_pages || !mmr_lens) {
        free(mmr_pages);
        free(mmr_lens);
        if (out_size) *out_size = 0;
        return NULL;
    }

    for (int i = 0; i < num_pages; i++) {
        mmr_pages[i] = encode_mmr_page_alloc(
            page_bitmaps[i],
            width_pixels,
            width_bytes,
            height_lines,
            &mmr_lens[i]
        );
        if (!mmr_pages[i] || mmr_lens[i] <= 0) {
            for (int k = 0; k <= i; k++) free(mmr_pages[k]);
            free(mmr_pages);
            free(mmr_lens);
            if (out_size) *out_size = 0;
            return NULL;
        }
    }

    if (add_duplex_pad) {
        uint8_t *blank = (uint8_t *)calloc((size_t)width_bytes * (size_t)height_lines, 1);
        if (!blank) {
            for (int k = 0; k < num_pages; k++) free(mmr_pages[k]);
            free(mmr_pages);
            free(mmr_lens);
            if (out_size) *out_size = 0;
            return NULL;
        }
        mmr_pages[num_pages] = encode_mmr_page_alloc(
            blank,
            width_pixels,
            width_bytes,
            height_lines,
            &mmr_lens[num_pages]
        );
        free(blank);
        if (!mmr_pages[num_pages] || mmr_lens[num_pages] <= 0) {
            for (int k = 0; k <= num_pages; k++) free(mmr_pages[k]);
            free(mmr_pages);
            free(mmr_lens);
            if (out_size) *out_size = 0;
            return NULL;
        }
    }

    StreamBuf b = { NULL, 0, 0, 0 };

    // 1. Prologue (Pkt 0 - 7)
    sb_write(&b, pkt_0, sizeof(pkt_0));
    sb_write(&b, pkt_1, sizeof(pkt_1));
    sb_write(&b, pkt_2, sizeof(pkt_2));

    uint8_t dyn_pkt_3[sizeof(pkt_3)];
    memcpy(dyn_pkt_3, pkt_3, sizeof(pkt_3));
    dyn_pkt_3[23] = (uint8_t)((total_job_pages >> 24) & 0xff);
    dyn_pkt_3[24] = (uint8_t)((total_job_pages >> 16) & 0xff);
    dyn_pkt_3[25] = (uint8_t)((total_job_pages >> 8) & 0xff);
    dyn_pkt_3[26] = (uint8_t)(total_job_pages & 0xff);
    sb_write(&b, dyn_pkt_3, sizeof(dyn_pkt_3));

    sb_write(&b, pkt_4, sizeof(pkt_4));
    sb_write(&b, pkt_5, sizeof(pkt_5));
    sb_write(&b, pkt_6, sizeof(pkt_6));
    sb_write(&b, pkt_7, sizeof(pkt_7));

    // 2. Pkt 8: Duplex On/Off
    uint8_t pkt_8[23];
    memcpy(pkt_8, pkt_7, 20);
    pkt_8[8] = 0x00; pkt_8[9] = 0x03;
    pkt_8[20] = 0x07; pkt_8[21] = 0xdf;
    pkt_8[22] = (duplex_mode > 0) ? 0x04 : 0x01;
    sb_write(&b, pkt_8, sizeof(pkt_8));

    // 3. Pkt 9: Duplex Binding (Long vs Short Edge)
    uint8_t pkt_9[23];
    memcpy(pkt_9, pkt_7, 20);
    pkt_9[8] = 0x00; pkt_9[9] = 0x03;
    pkt_9[20] = 0x07; pkt_9[21] = 0xe0;
    pkt_9[22] = (duplex_mode == 2) ? 0x03 : 0x04;
    sb_write(&b, pkt_9, sizeof(pkt_9));

    // 4. Pkt 10 - 13
    sb_write(&b, pkt_10, sizeof(pkt_10));

    uint8_t dyn_pkt_11[sizeof(pkt_11)];
    memcpy(dyn_pkt_11, pkt_11, sizeof(pkt_11));
    dyn_pkt_11[22] = (uint8_t)((total_job_pages >> 24) & 0xff);
    dyn_pkt_11[23] = (uint8_t)((total_job_pages >> 16) & 0xff);
    dyn_pkt_11[24] = (uint8_t)((total_job_pages >> 8) & 0xff);
    dyn_pkt_11[25] = (uint8_t)(total_job_pages & 0xff);
    sb_write(&b, dyn_pkt_11, sizeof(dyn_pkt_11));

    sb_write(&b, pkt_12, sizeof(pkt_12));
    sb_write(&b, pkt_13, sizeof(pkt_13));

    // 5. Dynamic Pkt 14 (Paper Size)
    uint8_t dyn_pkt_14[sizeof(pkt_14)];
    memcpy(dyn_pkt_14, pkt_14, sizeof(pkt_14));
    dyn_pkt_14[25] = profile.cpca_code;
    sb_write(&b, dyn_pkt_14, sizeof(dyn_pkt_14));

    // 6. Page 0 (First Page / BDL Init)
    uint8_t bdl_p0[128];
    uint8_t bdl_p0_prefix[] = {
        0x01, 0x01, 0xc1, 0x85,
        0x10, 0x00, 0x10, 0x56,
        0xc2, 0x00,
        0xd8, 0x84, 0x02, 0x58, // 600 DPI
        0xdd, 0x80, 0xc8,
        0xf0, 0x84, 0x08, 0x00,
        0x02, 0xc3, profile.bdl_code,
        0xc5, (uint8_t)(duplex_mode > 0 ? 0x01 : 0x00),
        0xc6, 0x00, 0x51, 0xf2, 0x00, 0x03
    };
    memcpy(bdl_p0, bdl_p0_prefix, sizeof(bdl_p0_prefix));
    int pidx = append_bdl_image_body(
        bdl_p0,
        (int)sizeof(bdl_p0_prefix),
        profile,
        width_pixels,
        height_lines,
        (uint32_t)mmr_lens[0]
    );
    write_bdl_page(&b, bdl_p0, pidx, mmr_pages[0], (uint32_t)mmr_lens[0]);

    // 7. Pages 1..N-1 (Transitions)
    for (int p = 1; p < total_job_pages; p++) {
        uint8_t bdl_trans[128];
        bdl_trans[0] = 0x01; // BDL channel marker
        bdl_trans[1] = 0x13; // End previous page / flip paper
        bdl_trans[2] = 0x03; // Begin new page
        int t_idx = append_bdl_image_body(
            bdl_trans,
            3,
            profile,
            width_pixels,
            height_lines,
            (uint32_t)mmr_lens[p]
        );
        write_bdl_page(&b, bdl_trans, t_idx, mmr_pages[p], (uint32_t)mmr_lens[p]);
    }

    // 8. Epilogue Trailers
    sb_write(&b, pkt_trailer_1, sizeof(pkt_trailer_1));
    sb_write(&b, pkt_trailer_2, sizeof(pkt_trailer_2));
    sb_write(&b, pkt_trailer_3, sizeof(pkt_trailer_3));
    sb_write(&b, pkt_trailer_4, sizeof(pkt_trailer_4));

    for (int i = 0; i < total_job_pages; i++) {
        free(mmr_pages[i]);
    }
    free(mmr_pages);
    free(mmr_lens);

    if (b.failed) {
        if (out_size) *out_size = 0;
        return NULL;
    }
    if (out_size) *out_size = b.size;
    return b.data;
}
