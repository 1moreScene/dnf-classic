//! AVX2 整数混合；八像素共用一次 SIMD 运算，舍入与 SSE2/标量一致。
use std::arch::x86_64::*;

/// 已预乘的 BGR0 每次合成八个像素。先读末块的原值，最后覆盖写回，非整块行尾也只加一次。
#[target_feature(enable = "avx2")]
pub(super) unsafe fn add_packed(output: &mut [u32], input: &[u32], mirror: bool) {
    let last = output.len() - 8;
    let reverse = _mm256_setr_epi32(7, 6, 5, 4, 3, 2, 1, 0);
    // SAFETY: 调用方检查长度相等且至少为八。每次下标都在 0..=last，非对齐读写完整八个像素。
    unsafe {
        let dst = output.as_mut_ptr();
        let block = |i: usize| {
            let src = input.as_ptr().add(if mirror { last - i } else { i });
            let raw = _mm256_loadu_si256(src.cast());
            let add = if mirror {
                _mm256_permutevar8x32_epi32(raw, reverse)
            } else {
                raw
            };
            _mm256_adds_epu8(_mm256_loadu_si256(dst.add(i).cast()), add)
        };
        let tail = block(last);
        for i in (0..last).step_by(8) {
            _mm256_storeu_si256(dst.add(i).cast(), block(i));
        }
        _mm256_storeu_si256(dst.add(last).cast(), tail);
    }
}

/// 对所有合法通道乘积精确执行四舍五入除以 255。
#[target_feature(enable = "avx2")]
unsafe fn divide_255(value: __m256i) -> __m256i {
    let rounded = _mm256_add_epi16(value, _mm256_set1_epi16(128));
    // 取 (rounded * 257) 的高 16 位等价于 (rounded + (rounded >> 8)) >> 8。
    _mm256_mulhi_epu16(rounded, _mm256_set1_epi16(257))
}

/// 调用方已核验 AVX2；每个读写块均为八像素的完整 32 字节。
#[target_feature(enable = "avx2")]
pub(super) unsafe fn compose<const ADD: bool>(
    output: &mut [u32],
    input: &[[u8; 4]],
    opacity: u8,
) -> usize {
    let len = output.len().min(input.len());
    if len < 8 {
        return 0;
    }
    // SAFETY: 每次从 0..=len-8 读取和写回完整八个像素。读写不要求对齐，源与目标不重叠。
    unsafe {
        let zero = _mm256_setzero_si256();
        let scale = _mm256_set1_epi16(i16::from(opacity));
        let swap = _mm256_setr_epi8(
            2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8, 11, 14, 13, 12, 15,
            2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8, 11, 14, 13, 12, 15,
        );
        let rgb_mask = _mm256_set1_epi32(0xffffff);
        let full_alpha = _mm256_set1_epi16(255);
        let dst = output.as_mut_ptr();
        let block = |i: usize| {
            let rgba = _mm256_loadu_si256(input.as_ptr().add(i).cast());
            let bgra = _mm256_shuffle_epi8(rgba, swap);
            let old = _mm256_loadu_si256(dst.add(i).cast());
            let mix = |colors, target| {
                let alpha = _mm256_shufflehi_epi16::<0xff>(_mm256_shufflelo_epi16::<0xff>(colors));
                let alpha = if opacity == 255 {
                    alpha
                } else {
                    divide_255(_mm256_mullo_epi16(alpha, scale))
                };
                let source = _mm256_mullo_epi16(colors, alpha);
                if ADD {
                    divide_255(source)
                } else {
                    divide_255(_mm256_add_epi16(
                        source,
                        _mm256_mullo_epi16(target, _mm256_sub_epi16(full_alpha, alpha)),
                    ))
                }
            };
            let color = _mm256_packus_epi16(
                mix(
                    _mm256_unpacklo_epi8(bgra, zero),
                    _mm256_unpacklo_epi8(old, zero),
                ),
                mix(
                    _mm256_unpackhi_epi8(bgra, zero),
                    _mm256_unpackhi_epi8(old, zero),
                ),
            );
            let rgb = _mm256_and_si256(color, rgb_mask);
            if ADD { _mm256_adds_epu8(old, rgb) } else { rgb }
        };
        // 末尾不足八像素时重用最后一整块。必须先读原背景再覆盖，重叠部分不能叠加两次。
        let last = len - 8;
        let tail = block(last);
        for i in (0..last).step_by(8) {
            _mm256_storeu_si256(dst.add(i).cast(), block(i));
        }
        _mm256_storeu_si256(dst.add(last).cast(), tail);
    }
    len
}

/// 纯色矩形将源颜色预乘一次，每批只需读取并衰减目标颜色。
#[target_feature(enable = "avx2")]
pub(super) unsafe fn solid(output: &mut [u32], color: [u8; 4]) -> usize {
    let alpha = u64::from(color[3]);
    let source = (u64::from(color[2]) * alpha)
        | ((u64::from(color[1]) * alpha) << 16)
        | ((u64::from(color[0]) * alpha) << 32);
    let source = _mm256_set1_epi64x(source as i64);
    let inverse = _mm256_set1_epi16(i16::from(255 - color[3]));
    let zero = _mm256_setzero_si256();
    let mask = _mm256_set1_epi32(0xffffff);
    let mut processed = 0;
    // SAFETY: 每个可变块完整包含八个 u32，所有指针读写都在该独占切片内部。
    unsafe {
        for dst in output.chunks_exact_mut(8) {
            let old = _mm256_loadu_si256(dst.as_ptr().cast());
            let low = divide_255(_mm256_add_epi16(
                source,
                _mm256_mullo_epi16(_mm256_unpacklo_epi8(old, zero), inverse),
            ));
            let high = divide_255(_mm256_add_epi16(
                source,
                _mm256_mullo_epi16(_mm256_unpackhi_epi8(old, zero), inverse),
            ));
            _mm256_storeu_si256(
                dst.as_mut_ptr().cast(),
                _mm256_and_si256(_mm256_packus_epi16(low, high), mask),
            );
            processed += 8;
        }
    }
    processed
}
