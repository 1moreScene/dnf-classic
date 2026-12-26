//! 已裁剪图像行的颜色合成；批量整数计算与逐点公式保持相同的两次舍入。
#[cfg(target_arch = "x86_64")]
mod avx;

/// 只选择当前 CPU 与操作系统均支持的 AVX2，其他机器继续走 SSE2 或标量路径。
pub(super) fn wide_supported() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

/// 未调色加法保留先调制 Alpha、再乘源颜色的顺序，不能合并或提前预乘。
#[inline]
pub(super) fn add_alpha(pixel: &mut u32, source: [u8; 4], opacity: u8) {
    let alpha = (u32::from(source[3]) * u32::from(opacity) + 127) / 255;
    super::add_rgb(
        pixel,
        [0, 1, 2].map(|i| ((u32::from(source[i]) * alpha + 127) / 255) as u8),
    );
}

/// 发光层预乘后与画布同为 BGR0。一次饱和相加四个像素，镜像仅颠倒像素顺序。
pub(super) fn add_packed_row(output: &mut [u32], input: &[u32], mirror: bool) {
    assert_eq!(output.len(), input.len());
    #[cfg(target_arch = "x86_64")]
    if input.len() >= 8 && wide_supported() {
        // SAFETY: 已验证 AVX2 和等长切片，至少有一个完整的八像素块。
        unsafe {
            avx::add_packed(output, input, mirror);
        }
        return;
    }
    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    if input.len() >= 4 {
        // 与 AVX2 一样先算末块再覆盖写回，短行的尾部无需逐像素拆分。
        let last = input.len() - 4;
        // SAFETY: 读写起点均不超过 last，完整四像素位于等长、互不重叠的切片中。
        unsafe {
            use std::arch::aarch64::*;
            let dst = output.as_mut_ptr();
            let block = |i| {
                let src = input.as_ptr().add(if mirror { last - i } else { i });
                let rgb = vld1q_u32(src);
                let rgb = if mirror {
                    let pairs = vrev64q_u32(rgb);
                    vextq_u32::<2>(pairs, pairs)
                } else {
                    rgb
                };
                vqaddq_u8(vld1q_u8(dst.add(i).cast()), vreinterpretq_u8_u32(rgb))
            };
            let tail = block(last);
            for i in (0..last).step_by(4) {
                vst1q_u8(dst.add(i).cast(), block(i));
            }
            vst1q_u8(dst.add(last).cast(), tail);
        }
        return;
    }
    let remaining = input.len();
    #[cfg(target_arch = "x86_64")]
    let remaining = {
        let mut remaining = remaining;
        for dst in output.chunks_exact_mut(4) {
            let start = if mirror {
                remaining - 4
            } else {
                input.len() - remaining
            };
            let src = &input[start..start + 4];
            // SAFETY: x86-64 提供 SSE2，两个切片均为完整四像素，非对齐读写不越界。
            unsafe {
                use std::arch::x86_64::*;
                let rgb = _mm_loadu_si128(src.as_ptr().cast());
                let rgb = if mirror {
                    _mm_shuffle_epi32::<0x1b>(rgb)
                } else {
                    rgb
                };
                let old = _mm_loadu_si128(dst.as_ptr().cast());
                _mm_storeu_si128(dst.as_mut_ptr().cast(), _mm_adds_epu8(old, rgb));
            }
            remaining -= 4;
        }
        remaining
    };
    let start = input.len() - remaining;
    for (i, dst) in output[start..].iter_mut().enumerate() {
        let [b, g, r, _] = input[if mirror { remaining - 1 - i } else { start + i }].to_le_bytes();
        super::add_rgb(dst, [r, g, b]);
    }
}

/// x86-64 基线包含 SSE2，每次处理四像素；其他平台和行尾使用同一整数公式。
pub(super) fn add_alpha_row(output: &mut [u32], input: &[[u8; 4]], opacity: u8) {
    compose_row::<true>(output, input, opacity);
}

/// 普通 Alpha 与加法共用裁剪后的行和两次舍入，避免半透明面板逐点执行通用图像分支。
pub(super) fn alpha_row(output: &mut [u32], input: &[[u8; 4]], opacity: u8) {
    compose_row::<false>(output, input, opacity);
}

/// RGB 未调色的普通混合与加法仅在目标颜色因子及饱和阶段不同。
fn compose_row<const ADD: bool>(output: &mut [u32], input: &[[u8; 4]], opacity: u8) {
    debug_assert_eq!(output.len(), input.len());
    #[cfg(target_arch = "x86_64")]
    if wide_supported() {
        // SAFETY: 上方已核对 CPU/OS 的 AVX2；内存边界由对应行切片保证。
        let processed = unsafe { avx::compose::<ADD>(output, input, opacity) };
        scalar::<ADD>(&mut output[processed..], &input[processed..], opacity);
        return;
    }
    #[cfg(target_arch = "x86_64")]
    let processed = {
        use std::arch::x86_64::*;
        let mut processed = 0;
        // SAFETY: x86-64 必备 SSE2；每块含四个 u32/四组 RGBA，即完整的 16 字节。
        // loadu/storeu 不要求对齐，输入与独占输出借用不重叠，行边界由切片保证。
        unsafe {
            let zero = _mm_setzero_si128();
            let alpha_scale = _mm_set1_epi16(i16::from(opacity));
            let red_mask = _mm_set1_epi32(0xff);
            let green_alpha_mask = _mm_set1_epi32(0xff00ff00u32 as i32);
            let rgb_mask = _mm_set1_epi32(0xffffff);
            let full_alpha = _mm_set1_epi16(255);
            for (dst, src) in output.chunks_exact_mut(4).zip(input.chunks_exact(4)) {
                let rgba = _mm_loadu_si128(src.as_ptr().cast());
                // RGBA 先变为 BGRA，源与窗口字节通道对齐后再做整数混合。
                let bgra = _mm_or_si128(
                    _mm_and_si128(rgba, green_alpha_mask),
                    _mm_or_si128(
                        _mm_slli_epi32::<16>(_mm_and_si128(rgba, red_mask)),
                        _mm_and_si128(_mm_srli_epi32::<16>(rgba), red_mask),
                    ),
                );
                let old = _mm_loadu_si128(dst.as_ptr().cast());
                let compose = |colors, target| {
                    let alpha = _mm_shufflehi_epi16::<0xff>(_mm_shufflelo_epi16::<0xff>(colors));
                    let alpha = divide_255(_mm_mullo_epi16(alpha, alpha_scale));
                    let source = _mm_mullo_epi16(colors, alpha);
                    if ADD {
                        divide_255(source)
                    } else {
                        let target = _mm_mullo_epi16(target, _mm_sub_epi16(full_alpha, alpha));
                        divide_255(_mm_add_epi16(source, target))
                    }
                };
                let color = _mm_packus_epi16(
                    compose(_mm_unpacklo_epi8(bgra, zero), _mm_unpacklo_epi8(old, zero)),
                    compose(_mm_unpackhi_epi8(bgra, zero), _mm_unpackhi_epi8(old, zero)),
                );
                let rgb = _mm_and_si128(color, rgb_mask);
                _mm_storeu_si128(
                    dst.as_mut_ptr().cast(),
                    if ADD { _mm_adds_epu8(old, rgb) } else { rgb },
                );
                processed += 4;
            }
        }
        processed
    };
    #[cfg(all(
        target_arch = "aarch64",
        target_feature = "neon",
        target_endian = "little"
    ))]
    if output.len() >= 8 && input.len() == output.len() {
        use std::arch::aarch64::*;
        let last = output.len() - 8;
        // SAFETY: 两个切片等长，起点均不超过 last，读写各 32 字节。小端画布按 BGR0 读取。
        unsafe {
            let round = |v| {
                // 最大值为 255²，加偏置和高字节后仍在 u16 内。
                let biased = vaddq_u16(v, vdupq_n_u16(128));
                vshrn_n_u16::<8>(vsraq_n_u16::<8>(biased, biased))
            };
            let dst = output.as_mut_ptr();
            let block = |i| {
                let rgba = vld4_u8(input.as_ptr().add(i).cast());
                let old = vld4_u8(dst.add(i).cast());
                let alpha = if opacity == 255 {
                    rgba.3
                } else {
                    round(vmull_u8(rgba.3, vdup_n_u8(opacity)))
                };
                let compose = |color, target| {
                    let source = vmull_u8(color, alpha);
                    if ADD {
                        vqadd_u8(target, round(source))
                    } else {
                        round(vmlal_u8(source, target, vmvn_u8(alpha)))
                    }
                };
                uint8x8x4_t(
                    compose(rgba.2, old.0),
                    compose(rgba.1, old.1),
                    compose(rgba.0, old.2),
                    vdup_n_u8(0),
                )
            };
            // 保留末八个像素的原始目标值，避免重叠部分混合两次。
            let tail = block(last);
            for i in (0..last).step_by(8) {
                vst4_u8(dst.add(i).cast(), block(i));
            }
            vst4_u8(dst.add(last).cast(), tail);
        }
        return;
    }
    #[cfg(not(target_arch = "x86_64"))]
    let processed = 0;
    scalar::<ADD>(&mut output[processed..], &input[processed..], opacity);
}

/// SIMD 行尾与其它平台复用相同的源 Alpha 舍入和颜色合成。
fn scalar<const ADD: bool>(output: &mut [u32], input: &[[u8; 4]], opacity: u8) {
    for (pixel, &rgba) in output.iter_mut().zip(input) {
        if ADD {
            add_alpha(pixel, rgba, opacity);
        } else {
            let mut source = rgba;
            source[3] = ((u32::from(source[3]) * u32::from(opacity) + 127) / 255) as u8;
            super::Canvas::blend_pixel(pixel, source);
        }
    }
}

/// 纯色矩形无需生成源像素行，常量颜色和 Alpha 在整段目标像素上共享。
pub(super) fn solid_row(output: &mut [u32], color: [u8; 4]) {
    if color[3] == 0 {
        return;
    }
    if color[3] == 255 {
        output.fill((u32::from(color[0]) << 16) | (u32::from(color[1]) << 8) | u32::from(color[2]));
        return;
    }
    #[cfg(target_arch = "x86_64")]
    let processed = {
        use std::arch::x86_64::*;
        let mut processed = if wide_supported() {
            // SAFETY: AVX2 已动态核验，目标的独占切片保证写入边界。
            unsafe { avx::solid(output, color) }
        } else {
            0
        };
        if output.len() - processed >= 4 {
            // SAFETY: x86-64 必备 SSE2；每块含四个完整 u32，所有未对齐读写均限于独占切片。
            unsafe {
                let alpha = u64::from(color[3]);
                let source = (u64::from(color[2]) * alpha)
                    | ((u64::from(color[1]) * alpha) << 16)
                    | ((u64::from(color[0]) * alpha) << 32);
                let source = _mm_set1_epi64x(source as i64);
                let inverse = _mm_set1_epi16(i16::from(255 - color[3]));
                let zero = _mm_setzero_si128();
                let mask = _mm_set1_epi32(0xffffff);
                for dst in output[processed..].chunks_exact_mut(4) {
                    let old = _mm_loadu_si128(dst.as_ptr().cast());
                    let low = divide_255(_mm_add_epi16(
                        source,
                        _mm_mullo_epi16(_mm_unpacklo_epi8(old, zero), inverse),
                    ));
                    let high = divide_255(_mm_add_epi16(
                        source,
                        _mm_mullo_epi16(_mm_unpackhi_epi8(old, zero), inverse),
                    ));
                    _mm_storeu_si128(
                        dst.as_mut_ptr().cast(),
                        _mm_and_si128(_mm_packus_epi16(low, high), mask),
                    );
                    processed += 4;
                }
            }
        }
        processed
    };
    #[cfg(not(target_arch = "x86_64"))]
    let processed = 0;
    for pixel in &mut output[processed..] {
        super::Canvas::blend_pixel(pixel, color);
    }
}

/// 对 0..65025 的通道乘积精确计算 (value + 127) / 255，16 位中间值不会溢出。
#[cfg(target_arch = "x86_64")]
#[inline]
unsafe fn divide_255(value: std::arch::x86_64::__m128i) -> std::arch::x86_64::__m128i {
    use std::arch::x86_64::*;
    // SAFETY: 调用方已保证 SSE2 可用；操作仅涉及寄存器，不访问内存。
    unsafe {
        let rounded = _mm_add_epi16(value, _mm_set1_epi16(128));
        _mm_srli_epi16::<8>(_mm_add_epi16(rounded, _mm_srli_epi16::<8>(rounded)))
    }
}

#[cfg(test)]
mod tests {
    /// 对照裁剪后每一种短行及非整块行尾，镜像仍以像素为单位。
    #[test]
    fn packed_additive_rows() {
        for n in 0..=160usize {
            let input: Vec<_> = (0..n).map(|i| (i as u32 * 0x12345) & 0xffffff).collect();
            for mirror in [false, true] {
                let mut actual: Vec<_> = (0..n).map(|i| (i as u32 * 0x28f59) & 0xffffff).collect();
                let mut expected = actual.clone();
                for (i, p) in expected.iter_mut().enumerate() {
                    let [b, g, r, _] = input[if mirror { n - 1 - i } else { i }].to_le_bytes();
                    super::super::add_rgb(p, [r, g, b]);
                }
                super::add_packed_row(&mut actual, &input, mirror);
                assert_eq!(actual, expected, "{n} {mirror}");
            }
        }
    }

    /// 普通透明混合与逐点结果逐通道相等，覆盖未对齐起点和所有行尾长度。
    #[test]
    fn alpha_rows_match_scalar() {
        let source: Vec<_> = (0..=255u8)
            .map(|a| [a.wrapping_mul(37), 255 - a, a / 2, a])
            .collect();
        for opacity in 0..=255 {
            for start in 0..16 {
                let mut expected = vec![0x71be4a; source.len()];
                let mut actual = expected.clone();
                super::scalar::<false>(&mut expected[start..], &source[start..], opacity);
                super::alpha_row(&mut actual[start..], &source[start..], opacity);
                assert_eq!(actual, expected, "{opacity} {start}");
            }
        }
    }

    /// 雾气裁剪后常只剩几个像素。非整块尾行与先前写入的像素重叠时仍只混色一次。
    #[test]
    fn clipped_translucent_rows() {
        let source: Vec<_> = (0..=96u8)
            .map(|i| [i, 255 - i, i.wrapping_mul(53), i.wrapping_mul(79)])
            .collect();
        for n in 0..=96 {
            for opacity in [0, 1, 128, 254, 255] {
                let mut actual: Vec<_> = (0..n + 2).map(|i| i as u32 * 0x10509).collect();
                let mut expected = actual.clone();
                super::scalar::<false>(&mut expected[1..1 + n], &source[1..1 + n], opacity);
                super::alpha_row(&mut actual[1..1 + n], &source[1..1 + n], opacity);
                assert_eq!(actual, expected, "{n} {opacity}");
            }
        }
    }

    /// 穷举源 Alpha 和对象 Alpha，覆盖批量块、非整块行尾、饱和及通道顺序。
    #[test]
    fn additive_rows_preserve_both_rounding_steps() {
        for alpha in 0..=255 {
            let source: Vec<_> = (0..9)
                .map(|i| [(i * 31) as u8, (255 - i * 17) as u8, (i * 73) as u8, alpha])
                .collect();
            for opacity in 0..=255 {
                let mut expected = vec![0x71be4a; source.len()];
                let mut actual = expected.clone();
                for (dst, &src) in expected.iter_mut().zip(&source) {
                    super::add_alpha(dst, src, opacity);
                }
                super::add_alpha_row(&mut actual, &source, opacity);
                assert_eq!(actual, expected, "source alpha {alpha}, opacity {opacity}");
            }
        }
    }
}
