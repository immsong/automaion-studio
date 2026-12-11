//! 전체 화면 캡처에서 등록 PNG를 찾는 Template Matching.
//!
//! 검색 범위는 캡처 버퍼 전체다. 검색 영역(ROI)은 받지 않는다.
//! Score는 RGB 제곱 오차의 평균 제곱근을 0~1로 바꾼 값이다. 1은 같은 RGB다.
//! 알파 채널은 비교하지 않는다. 임계값 이상인 위치 중 Score가 가장 높은 곳을 고르고,
//! Score가 같으면 위쪽 행부터, 같은 행에서는 왼쪽부터 본 첫 위치를 고른다.
//!
//! 좌표는 [`screen::ScreenCapture`]의 가상 화면 픽셀이다. DPI로 다시 나누지 않는다.

#![allow(dead_code)]

use std::io::Cursor;

use rustfft::FftPlanner;
use rustfft::num_complex::Complex;
use thiserror::Error;

use crate::screen::{self, ScreenCapture};

const RGB_CHANNELS: usize = 3;
const RGBA_CHANNELS: usize = 4;
/// 이보다 넓은 검색은 주파수 영역에서 제곱 오차를 구하고, 정수로 확인한다.
const DIRECT_COMPARISON_LIMIT: u128 = 400_000;

#[derive(Debug, Error)]
pub enum MatchError {
    #[error("failed to read the PNG template: {source}")]
    Png {
        #[from]
        source: png::DecodingError,
    },

    #[error("PNG color type {color_type} is not supported for template matching")]
    UnsupportedPng { color_type: String },

    #[error("template image is empty")]
    EmptyTemplate,

    #[error(
        "template size {template_width}x{template_height} does not fit the screen {screen_width}x{screen_height}"
    )]
    TemplateTooLarge {
        template_width: u32,
        template_height: u32,
        screen_width: u32,
        screen_height: u32,
    },

    #[error("similarity threshold {threshold} must be between 0 and 1")]
    InvalidThreshold { threshold: f64 },

    #[error("screen capture is invalid: {message}")]
    InvalidScreen { message: String },

    #[error("template image is invalid: {message}")]
    InvalidTemplate { message: String },

    #[error("matched screen coordinate is invalid: {message}")]
    Coordinate { message: String },
}

/// 등록 PNG를 RGB로 풀어 둔 Template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateImage {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

impl TemplateImage {
    pub fn from_png(bytes: &[u8]) -> Result<Self, MatchError> {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info()?;
        let output_size =
            reader
                .output_buffer_size()
                .ok_or_else(|| MatchError::InvalidTemplate {
                    message: "PNG frame is too large".to_string(),
                })?;
        let mut decoded = vec![0; output_size];
        let frame = reader.next_frame(&mut decoded)?;
        let pixels = &decoded[..frame.buffer_size()];

        Self::from_decoded(
            frame.width,
            frame.height,
            frame.color_type,
            frame.bit_depth,
            pixels,
        )
    }

    pub fn from_rgb(width: u32, height: u32, rgb: Vec<u8>) -> Result<Self, MatchError> {
        let template = Self { width, height, rgb };
        template.validate()?;
        Ok(template)
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    fn from_decoded(
        width: u32,
        height: u32,
        color_type: png::ColorType,
        bit_depth: png::BitDepth,
        pixels: &[u8],
    ) -> Result<Self, MatchError> {
        if bit_depth != png::BitDepth::Eight {
            return Err(MatchError::UnsupportedPng {
                color_type: format!("{color_type:?} {bit_depth:?}"),
            });
        }

        let rgb = match color_type {
            png::ColorType::Rgb => {
                expect_len(pixels, rgb_byte_len(width, height)?, "PNG")?;
                pixels.to_vec()
            }
            png::ColorType::Rgba => {
                expect_len(pixels, rgba_byte_len(width, height)?, "PNG")?;
                let mut rgb = Vec::with_capacity(rgb_byte_len(width, height)?);
                for pixel in pixels.as_chunks::<RGBA_CHANNELS>().0 {
                    rgb.extend_from_slice(&pixel[..RGB_CHANNELS]);
                }
                rgb
            }
            png::ColorType::Grayscale => {
                expect_len(pixels, gray_byte_len(width, height)?, "PNG")?;
                let mut rgb = Vec::with_capacity(rgb_byte_len(width, height)?);
                for gray in pixels {
                    rgb.extend_from_slice(&[*gray, *gray, *gray]);
                }
                rgb
            }
            png::ColorType::GrayscaleAlpha => {
                expect_len(pixels, gray_alpha_byte_len(width, height)?, "PNG")?;
                let mut rgb = Vec::with_capacity(rgb_byte_len(width, height)?);
                for pixel in pixels.as_chunks::<2>().0 {
                    let gray = pixel[0];
                    rgb.extend_from_slice(&[gray, gray, gray]);
                }
                rgb
            }
            other => {
                return Err(MatchError::UnsupportedPng {
                    color_type: format!("{other:?}"),
                });
            }
        };

        Self::from_rgb(width, height, rgb)
    }

    fn validate(&self) -> Result<(), MatchError> {
        if self.width == 0 || self.height == 0 {
            return Err(MatchError::EmptyTemplate);
        }

        let expected = rgb_byte_len(self.width, self.height)?;
        if self.rgb.len() != expected {
            return Err(MatchError::InvalidTemplate {
                message: format!(
                    "pixel buffer length is {}, expected {expected} for {}x{}",
                    self.rgb.len(),
                    self.width,
                    self.height
                ),
            });
        }
        Ok(())
    }
}

/// 임계값을 통과했는지만 다르고, 좌표와 Score의 의미는 같다.
#[derive(Debug, Clone, PartialEq)]
pub enum MatchOutcome {
    Found(MatchResult),
    NotFound(MatchResult),
}

/// 전체 화면에서 Score가 가장 높은 후보.
///
/// `x`와 `y`는 검출 영역의 좌측 상단 화면 좌표다.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchResult {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub score: f64,
}

impl MatchResult {
    /// 좌측 상단에 이미지 내부 오프셋을 더한 화면 좌표.
    pub fn point_from_top_left(
        &self,
        offset_x: i32,
        offset_y: i32,
    ) -> Result<(i32, i32), MatchError> {
        Ok((
            add_coordinate(self.x, offset_x)?,
            add_coordinate(self.y, offset_y)?,
        ))
    }

    /// 검출 영역의 중심. 짝수 크기면 기하학적 중심의 오른쪽·아래 픽셀이다.
    pub fn center(&self) -> Result<(i32, i32), MatchError> {
        self.point_from_top_left(half_extent(self.width), half_extent(self.height))
    }

    /// 중심에서 오프셋만큼 이동한 화면 좌표.
    pub fn point_from_center(
        &self,
        offset_x: i32,
        offset_y: i32,
    ) -> Result<(i32, i32), MatchError> {
        let (center_x, center_y) = self.center()?;
        Ok((
            add_coordinate(center_x, offset_x)?,
            add_coordinate(center_y, offset_y)?,
        ))
    }
}

/// 캡처 전체와 Template를 비교한다.
///
/// 임계값 미만의 최고 후보는 [`MatchOutcome::NotFound`]다. PNG 손상, 크기 불일치,
/// 임계값 오류, 좌표 변환 실패는 [`MatchError`]다.
pub fn find_best_match(
    screen: &ScreenCapture,
    template: &TemplateImage,
    min_score: f64,
) -> Result<MatchOutcome, MatchError> {
    validate_threshold(min_score)?;
    validate_screen(screen)?;
    template.validate()?;
    ensure_template_fits(screen, template)?;

    let best = best_candidate(screen, template);
    let (x, y) = screen
        .pixel_to_screen(best.pixel_x, best.pixel_y)
        .ok_or_else(|| MatchError::Coordinate {
            message: format!(
                "pixel ({}, {}) does not map onto the virtual screen",
                best.pixel_x, best.pixel_y
            ),
        })?;
    let result = MatchResult {
        x,
        y,
        width: template.width,
        height: template.height,
        score: best.score,
    };

    if result.score >= min_score {
        Ok(MatchOutcome::Found(result))
    } else {
        Ok(MatchOutcome::NotFound(result))
    }
}

struct Candidate {
    pixel_x: u32,
    pixel_y: u32,
    ssd: u128,
    score: f64,
}

fn best_candidate(screen: &ScreenCapture, template: &TemplateImage) -> Candidate {
    let samples = template.width as u128 * template.height as u128 * RGB_CHANNELS as u128;
    let max_x = screen.width - template.width;
    let max_y = screen.height - template.height;
    let comparisons = (max_x as u128 + 1)
        * (max_y as u128 + 1)
        * template.width as u128
        * template.height as u128;

    if comparisons > DIRECT_COMPARISON_LIMIT
        && let Some(candidate) = best_candidate_fft(screen, template, samples, max_x, max_y)
    {
        return candidate;
    }

    best_candidate_direct(screen, template, samples, max_x, max_y)
}

fn best_candidate_direct(
    screen: &ScreenCapture,
    template: &TemplateImage,
    samples: u128,
    max_x: u32,
    max_y: u32,
) -> Candidate {
    let mut best: Option<Candidate> = None;

    for pixel_y in 0..=max_y {
        for pixel_x in 0..=max_x {
            let limit = best.as_ref().map(|candidate| candidate.ssd);
            let Some(ssd) = window_ssd(screen, template, pixel_x, pixel_y, limit) else {
                continue;
            };
            best = Some(consider(best, pixel_x, pixel_y, ssd, samples));
        }
    }

    best.expect("template fits inside the screen")
}

fn best_candidate_fft(
    screen: &ScreenCapture,
    template: &TemplateImage,
    samples: u128,
    max_x: u32,
    max_y: u32,
) -> Option<Candidate> {
    let mut ssd_map = vec![0.0_f64; (max_x as usize + 1) * (max_y as usize + 1)];
    for channel in 0..RGB_CHANNELS {
        let correlation = channel_correlation(screen, template, channel)?;
        let integral = square_integral(screen, channel);
        let template_energy = template_energy(template, channel);
        let stride = screen.width as usize + 1;
        let valid_width = max_x as usize + 1;

        for pixel_y in 0..=max_y as usize {
            for pixel_x in 0..=max_x as usize {
                let screen_energy = area_sum(
                    &integral,
                    stride,
                    pixel_x,
                    pixel_y,
                    template.width as usize,
                    template.height as usize,
                );
                let index = pixel_y * valid_width + pixel_x;
                let correlation = correlation[pixel_y * screen.width as usize + pixel_x];
                ssd_map[index] += (screen_energy + template_energy) as f64 - 2.0 * correlation;
            }
        }
    }

    let mut best_ssd: Option<u128> = None;
    let mut best_pixel = (0_u32, 0_u32);
    for pixel_y in 0..=max_y {
        for pixel_x in 0..=max_x {
            let ssd =
                integer_ssd(ssd_map[pixel_y as usize * (max_x as usize + 1) + pixel_x as usize])?;
            if best_ssd.is_none_or(|current| ssd < current) {
                best_ssd = Some(ssd);
                best_pixel = (pixel_x, pixel_y);
            }
        }
    }

    let rounded = best_ssd?;
    let exact = window_ssd(screen, template, best_pixel.0, best_pixel.1, None)?;
    if exact != rounded {
        return None;
    }

    Some(Candidate {
        pixel_x: best_pixel.0,
        pixel_y: best_pixel.1,
        ssd: exact,
        score: score_from_ssd(exact, samples),
    })
}

fn integer_ssd(ssd: f64) -> Option<u128> {
    if !ssd.is_finite() {
        return None;
    }

    let nearest = if (-0.5..0.0).contains(&ssd) {
        0.0
    } else {
        ssd.round()
    };
    if nearest < 0.0 || (ssd - nearest).abs() > 0.45 {
        return None;
    }
    Some(nearest as u128)
}

fn channel_correlation(
    screen: &ScreenCapture,
    template: &TemplateImage,
    channel: usize,
) -> Option<Vec<f64>> {
    let width = screen.width as usize;
    let height = screen.height as usize;
    let length = width.checked_mul(height)?;
    let mut screen_freq = vec![Complex::new(0.0, 0.0); length];
    let mut template_freq = vec![Complex::new(0.0, 0.0); length];

    for y in 0..height {
        for x in 0..width {
            let pixel = screen.pixels[(y * width + x) * RGBA_CHANNELS + channel];
            screen_freq[y * width + x] = Complex::new(pixel as f64, 0.0);
        }
    }
    for y in 0..template.height as usize {
        for x in 0..template.width as usize {
            let pixel = template.rgb[(y * template.width as usize + x) * RGB_CHANNELS + channel];
            template_freq[y * width + x] = Complex::new(pixel as f64, 0.0);
        }
    }

    let mut planner = FftPlanner::<f64>::new();
    transform_2d(&mut screen_freq, width, height, false, &mut planner);
    transform_2d(&mut template_freq, width, height, false, &mut planner);
    for (screen_bin, template_bin) in screen_freq.iter_mut().zip(&template_freq) {
        *screen_bin *= template_bin.conj();
    }
    transform_2d(&mut screen_freq, width, height, true, &mut planner);

    let scale = length as f64;
    Some(
        screen_freq
            .into_iter()
            .map(|value| value.re / scale)
            .collect(),
    )
}

fn transform_2d(
    data: &mut [Complex<f64>],
    width: usize,
    height: usize,
    inverse: bool,
    planner: &mut FftPlanner<f64>,
) {
    let row_fft = if inverse {
        planner.plan_fft_inverse(width)
    } else {
        planner.plan_fft_forward(width)
    };
    let column_fft = if inverse {
        planner.plan_fft_inverse(height)
    } else {
        planner.plan_fft_forward(height)
    };
    let mut scratch = vec![
        Complex::<f64>::new(0.0, 0.0);
        row_fft
            .get_inplace_scratch_len()
            .max(column_fft.get_inplace_scratch_len())
    ];

    for row in data.chunks_exact_mut(width) {
        row_fft.process_with_scratch(row, &mut scratch);
    }

    let mut column = vec![Complex::new(0.0, 0.0); height];
    for x in 0..width {
        for y in 0..height {
            column[y] = data[y * width + x];
        }
        column_fft.process_with_scratch(&mut column, &mut scratch);
        for y in 0..height {
            data[y * width + x] = column[y];
        }
    }
}

fn square_integral(screen: &ScreenCapture, channel: usize) -> Vec<u64> {
    let width = screen.width as usize;
    let height = screen.height as usize;
    let stride = width + 1;
    let mut integral = vec![0_u64; stride * (height + 1)];

    for y in 0..height {
        let mut row_sum = 0_u64;
        for x in 0..width {
            let pixel = screen.pixels[(y * width + x) * RGBA_CHANNELS + channel] as u64;
            row_sum += pixel * pixel;
            integral[(y + 1) * stride + (x + 1)] = integral[y * stride + (x + 1)] + row_sum;
        }
    }

    integral
}

fn area_sum(
    integral: &[u64],
    stride: usize,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) -> u64 {
    let x2 = x + width;
    let y2 = y + height;
    integral[y2 * stride + x2] + integral[y * stride + x]
        - integral[y * stride + x2]
        - integral[y2 * stride + x]
}

fn template_energy(template: &TemplateImage, channel: usize) -> u64 {
    let mut energy = 0_u64;
    for pixel in template.rgb.as_chunks::<RGB_CHANNELS>().0 {
        let value = pixel[channel] as u64;
        energy += value * value;
    }
    energy
}

fn consider(
    best: Option<Candidate>,
    pixel_x: u32,
    pixel_y: u32,
    ssd: u128,
    samples: u128,
) -> Candidate {
    let Some(current) = best else {
        return Candidate {
            pixel_x,
            pixel_y,
            ssd,
            score: score_from_ssd(ssd, samples),
        };
    };
    if ssd >= current.ssd {
        return current;
    }

    let score = score_from_ssd(ssd, samples);
    if score <= current.score {
        return current;
    }

    Candidate {
        pixel_x,
        pixel_y,
        ssd,
        score,
    }
}

/// 지금까지의 최소 오차 이상이면 `None`이다. 남은 채널 오차는 음수가 될 수 없다.
fn window_ssd(
    screen: &ScreenCapture,
    template: &TemplateImage,
    pixel_x: u32,
    pixel_y: u32,
    limit: Option<u128>,
) -> Option<u128> {
    let mut ssd = 0u128;
    for template_y in 0..template.height {
        for template_x in 0..template.width {
            ssd += pixel_ssd(
                screen,
                template,
                pixel_x + template_x,
                pixel_y + template_y,
                template_x,
                template_y,
            );
            if let Some(limit) = limit
                && ssd >= limit
            {
                return None;
            }
        }
    }
    Some(ssd)
}

fn pixel_ssd(
    screen: &ScreenCapture,
    template: &TemplateImage,
    screen_x: u32,
    screen_y: u32,
    template_x: u32,
    template_y: u32,
) -> u128 {
    let screen_index =
        (screen_y as usize * screen.width as usize + screen_x as usize) * RGBA_CHANNELS;
    let template_index =
        (template_y as usize * template.width as usize + template_x as usize) * RGB_CHANNELS;
    let screen_px = &screen.pixels[screen_index..screen_index + RGB_CHANNELS];
    let template_px = &template.rgb[template_index..template_index + RGB_CHANNELS];

    let dr = screen_px[0] as i32 - template_px[0] as i32;
    let dg = screen_px[1] as i32 - template_px[1] as i32;
    let db = screen_px[2] as i32 - template_px[2] as i32;
    (dr * dr + dg * dg + db * db) as u128
}

/// 1은 채널 오차가 없는 경우다. 채널이 모두 255만큼 다르면 0이다.
fn score_from_ssd(ssd: u128, samples: u128) -> f64 {
    if ssd == 0 {
        return 1.0;
    }

    let mean_square = (ssd as f64) / (samples as f64);
    let score = 1.0 - mean_square.sqrt() / 255.0;
    score.clamp(0.0, 1.0)
}

fn validate_threshold(min_score: f64) -> Result<(), MatchError> {
    if min_score.is_finite() && (0.0..=1.0).contains(&min_score) {
        return Ok(());
    }
    Err(MatchError::InvalidThreshold {
        threshold: min_score,
    })
}

fn validate_screen(screen: &ScreenCapture) -> Result<(), MatchError> {
    if screen.width == 0 || screen.height == 0 {
        return Err(MatchError::InvalidScreen {
            message: "screen capture is empty".to_string(),
        });
    }

    let expected = screen::rgba_byte_len(screen.width, screen.height).map_err(|error| {
        MatchError::InvalidScreen {
            message: error.to_string(),
        }
    })?;
    if screen.pixels.len() != expected {
        return Err(MatchError::InvalidScreen {
            message: format!(
                "pixel buffer length is {}, expected {expected} for {}x{}",
                screen.pixels.len(),
                screen.width,
                screen.height
            ),
        });
    }
    Ok(())
}

fn ensure_template_fits(
    screen: &ScreenCapture,
    template: &TemplateImage,
) -> Result<(), MatchError> {
    if template.width <= screen.width && template.height <= screen.height {
        return Ok(());
    }
    Err(MatchError::TemplateTooLarge {
        template_width: template.width,
        template_height: template.height,
        screen_width: screen.width,
        screen_height: screen.height,
    })
}

fn half_extent(size: u32) -> i32 {
    (size / 2) as i32
}

fn add_coordinate(origin: i32, offset: i32) -> Result<i32, MatchError> {
    origin
        .checked_add(offset)
        .ok_or_else(|| MatchError::Coordinate {
            message: format!("screen coordinate {origin} + {offset} overflows"),
        })
}

fn rgb_byte_len(width: u32, height: u32) -> Result<usize, MatchError> {
    byte_len(width, height, RGB_CHANNELS, "template")
}

fn rgba_byte_len(width: u32, height: u32) -> Result<usize, MatchError> {
    byte_len(width, height, RGBA_CHANNELS, "template")
}

fn gray_byte_len(width: u32, height: u32) -> Result<usize, MatchError> {
    byte_len(width, height, 1, "template")
}

fn gray_alpha_byte_len(width: u32, height: u32) -> Result<usize, MatchError> {
    byte_len(width, height, 2, "template")
}

fn byte_len(width: u32, height: u32, channels: usize, kind: &str) -> Result<usize, MatchError> {
    (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(channels))
        .ok_or_else(|| MatchError::InvalidTemplate {
            message: format!("{kind} size {width}x{height} is too large"),
        })
}

fn expect_len(pixels: &[u8], expected: usize, kind: &str) -> Result<(), MatchError> {
    if pixels.len() == expected {
        return Ok(());
    }
    Err(MatchError::InvalidTemplate {
        message: format!(
            "{kind} pixel buffer length is {}, expected {expected}",
            pixels.len()
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::MonitorInfo;

    fn template(width: u32, height: u32, rgb: Vec<u8>) -> TemplateImage {
        TemplateImage::from_rgb(width, height, rgb).expect("template")
    }

    fn solid(width: u32, height: u32, color: [u8; 3]) -> TemplateImage {
        let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
        for _ in 0..width * height {
            rgb.extend_from_slice(&color);
        }
        template(width, height, rgb)
    }

    fn capture_at(origin: (i32, i32), width: u32, height: u32, pixels: Vec<u8>) -> ScreenCapture {
        ScreenCapture {
            origin_x: origin.0,
            origin_y: origin.1,
            width,
            height,
            pixels,
            monitors: vec![MonitorInfo {
                name: r"\\.\DISPLAY1".to_string(),
                x: 0,
                y: 0,
                width,
                height,
                dpi_x: 96,
                dpi_y: 96,
                primary: true,
            }],
        }
    }

    fn blank(width: u32, height: u32, color: [u8; 3]) -> Vec<u8> {
        let mut pixels = vec![0; width as usize * height as usize * 4];
        for pixel in pixels.chunks_exact_mut(4) {
            pixel[0] = color[0];
            pixel[1] = color[1];
            pixel[2] = color[2];
            pixel[3] = 255;
        }
        pixels
    }

    fn paint(pixels: &mut [u8], width: u32, at: (u32, u32), image: &TemplateImage) {
        for template_y in 0..image.height {
            for template_x in 0..image.width {
                let screen_index = ((at.1 + template_y) as usize * width as usize
                    + (at.0 + template_x) as usize)
                    * 4;
                let template_index =
                    (template_y as usize * image.width as usize + template_x as usize) * 3;
                pixels[screen_index..screen_index + 3]
                    .copy_from_slice(&image.rgb[template_index..template_index + 3]);
                pixels[screen_index + 3] = 255;
            }
        }
    }

    fn found(screen: &ScreenCapture, image: &TemplateImage, min_score: f64) -> MatchResult {
        match find_best_match(screen, image, min_score).expect("match") {
            MatchOutcome::Found(result) => result,
            MatchOutcome::NotFound(result) => panic!("not found, best score {}", result.score),
        }
    }

    #[test]
    fn exact_match_uses_virtual_screen_pixels_without_dpi_scaling() {
        let image = solid(2, 2, [20, 40, 60]);
        let mut pixels = blank(40, 20, [0, 0, 0]);
        // 144 DPI 모니터 안의 화면 좌표 (-10, 4)는 캡처 픽셀 (10, 4)이다.
        paint(&mut pixels, 40, (10, 4), &image);
        let mut screen = capture_at((-20, 0), 40, 20, pixels);
        screen.monitors = vec![
            MonitorInfo {
                name: r"\\.\DISPLAY2".to_string(),
                x: -20,
                y: 0,
                width: 20,
                height: 20,
                dpi_x: 144,
                dpi_y: 144,
                primary: false,
            },
            MonitorInfo {
                name: r"\\.\DISPLAY1".to_string(),
                x: 0,
                y: 0,
                width: 20,
                height: 20,
                dpi_x: 96,
                dpi_y: 96,
                primary: true,
            },
        ];

        let result = found(&screen, &image, 0.95);
        let scaled_by_dpi = -20 + 10 * 96 / 144;
        assert_ne!(result.x, scaled_by_dpi);
        assert_eq!(
            result,
            MatchResult {
                x: -10,
                y: 4,
                width: 2,
                height: 2,
                score: 1.0,
            }
        );
        assert_eq!(result.center().expect("center"), (-9, 5));
        assert_eq!(result.point_from_top_left(1, 0).expect("offset"), (-9, 4));
        assert_eq!(
            result.point_from_center(-1, 2).expect("center offset"),
            (-10, 7)
        );
    }

    #[test]
    fn best_score_wins_over_an_earlier_candidate_above_the_threshold() {
        let exact = solid(2, 2, [200, 200, 200]);
        let mut weaker = exact.clone();
        weaker.rgb[0] = 190;
        weaker.rgb[1] = 190;
        weaker.rgb[2] = 190;

        let mut pixels = blank(8, 6, [0, 0, 0]);
        paint(&mut pixels, 8, (0, 0), &weaker);
        paint(&mut pixels, 8, (6, 4), &exact);
        let screen = capture_at((-8, -4), 8, 6, pixels);

        let result = found(&screen, &exact, 0.95);
        assert_eq!((result.x, result.y), (-2, 0));
        assert_eq!(result.score, 1.0);
        assert_eq!(result.width, 2);
        assert_eq!(result.height, 2);
    }

    #[test]
    fn equal_scores_keep_the_first_top_left_candidate() {
        let image = solid(2, 2, [7, 8, 9]);
        let mut pixels = blank(8, 6, [1, 1, 1]);
        paint(&mut pixels, 8, (4, 1), &image);
        paint(&mut pixels, 8, (1, 1), &image);
        paint(&mut pixels, 8, (1, 3), &image);
        let screen = capture_at((100, -50), 8, 6, pixels);

        let result = found(&screen, &image, 1.0);
        assert_eq!(
            result,
            MatchResult {
                x: 101,
                y: -49,
                width: 2,
                height: 2,
                score: 1.0,
            }
        );
    }

    #[test]
    fn score_below_the_threshold_is_not_found_and_not_an_error() {
        let image = solid(1, 1, [0, 0, 0]);
        let screen = capture_at((0, 0), 2, 1, blank(2, 1, [255, 0, 0]));
        let outcome = find_best_match(&screen, &image, 0.95).expect("search");

        match outcome {
            MatchOutcome::NotFound(result) => {
                assert!(result.score < 0.95, "{}", result.score);
                assert_eq!(
                    (result.x, result.y, result.width, result.height),
                    (0, 0, 1, 1)
                );
                let accepted = find_best_match(&screen, &image, result.score).expect("boundary");
                assert!(matches!(accepted, MatchOutcome::Found(_)));
                let stricter = (result.score + 1.0) / 2.0;
                let rejected = find_best_match(&screen, &image, stricter).expect("stricter");
                assert!(matches!(rejected, MatchOutcome::NotFound(_)));
            }
            MatchOutcome::Found(result) => panic!("found with score {}", result.score),
        }
    }

    #[test]
    fn invalid_input_is_a_match_error() {
        let image = solid(2, 2, [1, 2, 3]);
        let screen = capture_at((0, 0), 3, 3, blank(3, 3, [0, 0, 0]));

        let threshold = find_best_match(&screen, &image, f64::NAN).expect_err("nan");
        assert!(threshold.to_string().contains("threshold"), "{threshold}");

        let negative = find_best_match(&screen, &image, -0.01).expect_err("negative");
        assert!(negative.to_string().contains("threshold"), "{negative}");

        let above = find_best_match(&screen, &image, 1.01).expect_err("above");
        assert!(above.to_string().contains("threshold"), "{above}");

        let too_large = solid(4, 1, [1, 2, 3]);
        let error = find_best_match(&screen, &too_large, 0.9).expect_err("fit");
        assert!(error.to_string().contains("does not fit"), "{error}");

        let mut short = screen.clone();
        short.pixels.pop();
        let error = find_best_match(&short, &image, 0.9).expect_err("buffer");
        assert!(error.to_string().contains("pixel buffer length"), "{error}");

        let empty = TemplateImage::from_rgb(0, 2, Vec::new()).expect_err("empty");
        assert!(empty.to_string().contains("empty"), "{empty}");

        let png = TemplateImage::from_png(b"not a png").expect_err("png");
        assert!(png.to_string().contains("PNG"), "{png}");
    }

    #[test]
    fn png_templates_match_rgb_and_ignore_alpha() {
        let rgb = encode_png(2, 1, png::ColorType::Rgb, &[1, 2, 3, 4, 5, 6]);
        let rgba = encode_png(2, 1, png::ColorType::Rgba, &[1, 2, 3, 0, 4, 5, 6, 255]);
        let gray = encode_png(2, 1, png::ColorType::Grayscale, &[9, 8]);
        let gray16 = encode_png16(&[0xAB, 0x00, 0x10, 0xFF]);

        let from_rgb = TemplateImage::from_png(&rgb).expect("rgb");
        let from_rgba = TemplateImage::from_png(&rgba).expect("rgba");
        assert_eq!(from_rgb, from_rgba);
        assert_eq!(from_rgb.rgb, vec![1, 2, 3, 4, 5, 6]);

        let from_gray = TemplateImage::from_png(&gray).expect("gray");
        assert_eq!(from_gray.rgb, vec![9, 9, 9, 8, 8, 8]);

        let from_gray16 = TemplateImage::from_png(&gray16).expect("gray16");
        assert_eq!(from_gray16.rgb, vec![0xAB, 0xAB, 0xAB, 0x10, 0x10, 0x10]);

        let mut pixels = blank(4, 2, [0, 0, 0]);
        paint(&mut pixels, 4, (2, 1), &from_rgba);
        let screen = capture_at((-3, 5), 4, 2, pixels);
        let result = found(&screen, &from_rgb, 0.99);
        assert_eq!((result.x, result.y), (-1, 6));
        assert_eq!(result.score, 1.0);
    }

    #[cfg(not(debug_assertions))]
    #[test]
    fn worst_case_search_stays_usable_on_a_desktop_sized_capture() {
        let width = 1920u32;
        let height = 1080u32;
        let image = solid(48, 32, [240, 240, 240]);
        let screen = capture_at(
            (-1920, -1080),
            width,
            height,
            blank(width, height, [20, 30, 40]),
        );
        let started = std::time::Instant::now();
        let outcome = find_best_match(&screen, &image, 0.99).expect("search");
        let elapsed = started.elapsed();
        let MatchOutcome::NotFound(result) = outcome else {
            panic!("uniform mismatch should stay below the threshold");
        };
        assert_eq!((result.x, result.y), (-1920, -1080));
        assert!(elapsed.as_millis() < 2000, "{elapsed:?}");
    }

    #[test]
    fn frequency_search_matches_a_direct_comparison() {
        let width = 90u32;
        let height = 70u32;
        let template_width = 20u32;
        let template_height = 15u32;
        let mut pixels = vec![0; width as usize * height as usize * 4];
        for y in 0..height {
            for x in 0..width {
                let index = (y as usize * width as usize + x as usize) * 4;
                pixels[index] = (x * 13 + y * 5) as u8;
                pixels[index + 1] = (x * 3 + y * 17 + 20) as u8;
                pixels[index + 2] = x.wrapping_mul(9).wrapping_add(y * 11) as u8;
                pixels[index + 3] = 255;
            }
        }

        let mut template_rgb = vec![0; template_width as usize * template_height as usize * 3];
        for y in 0..template_height {
            for x in 0..template_width {
                let screen_index = ((22 + y) as usize * width as usize + (40 + x) as usize) * 4;
                let template_index = (y as usize * template_width as usize + x as usize) * 3;
                template_rgb[template_index..template_index + 3]
                    .copy_from_slice(&pixels[screen_index..screen_index + 3]);
            }
        }
        let mut image = template(template_width, template_height, template_rgb);
        image.rgb[4] = image.rgb[4].wrapping_add(15);
        let weaker = image.clone();
        paint(&mut pixels, width, (4, 6), &weaker);
        image.rgb[4] = image.rgb[4].wrapping_sub(15);
        paint(&mut pixels, width, (40, 22), &image);

        let screen = capture_at((-30, -10), width, height, pixels);
        let comparisons = (width - template_width + 1) as u128
            * (height - template_height + 1) as u128
            * template_width as u128
            * template_height as u128;
        assert!(comparisons > DIRECT_COMPARISON_LIMIT);

        let result = found(&screen, &image, 0.5);
        let (expected_x, expected_y, expected_ssd) = direct_best(&screen, &image).expect("direct");
        assert_eq!(
            (result.x, result.y),
            (-30 + expected_x as i32, -10 + expected_y as i32)
        );
        assert_eq!((expected_x, expected_y), (40, 22));
        assert_eq!(result.score, score_from_ssd(expected_ssd, 20 * 15 * 3));
    }

    #[test]
    fn sliding_search_matches_a_direct_comparison() {
        let width = 18u32;
        let height = 11u32;
        let template_width = 5u32;
        let template_height = 4u32;
        let mut screen_pixels = vec![0; width as usize * height as usize * 4];
        let mut template_rgb = vec![0; template_width as usize * template_height as usize * 3];
        for y in 0..height {
            for x in 0..width {
                let color = [
                    (x * 17 + y * 3) as u8,
                    (x * 9 + y * 13 + 40) as u8,
                    (x * 5).wrapping_add(y * 7) as u8,
                ];
                let index = (y as usize * width as usize + x as usize) * 4;
                screen_pixels[index..index + 3].copy_from_slice(&color);
                screen_pixels[index + 3] = 255;
            }
        }
        for y in 0..template_height {
            for x in 0..template_width {
                let screen_x = 7 + x;
                let screen_y = 3 + y;
                let screen_index = (screen_y as usize * width as usize + screen_x as usize) * 4;
                let template_index = (y as usize * template_width as usize + x as usize) * 3;
                template_rgb[template_index..template_index + 3]
                    .copy_from_slice(&screen_pixels[screen_index..screen_index + 3]);
            }
        }
        let mut image = template(template_width, template_height, template_rgb);
        image.rgb[0] = image.rgb[0].wrapping_add(12);
        let screen = capture_at((-11, -6), width, height, screen_pixels);
        let result = found(&screen, &image, 0.0);
        let (expected_x, expected_y, expected_ssd) = direct_best(&screen, &image).expect("direct");

        assert_eq!(result.x, screen.origin_x + expected_x as i32);
        assert_eq!(result.y, screen.origin_y + expected_y as i32);
        assert_eq!(result.score, score_from_ssd(expected_ssd, 5 * 4 * 3));
        assert!(expected_ssd > 0);
    }

    #[test]
    fn coordinate_offsets_overflow_instead_of_wrapping() {
        let result = MatchResult {
            x: 10,
            y: i32::MIN,
            width: 4,
            height: 2,
            score: 1.0,
        };

        assert_eq!(result.center().expect("center"), (12, i32::MIN + 1));
        assert_eq!(
            result.point_from_top_left(-4, 0).expect("negative"),
            (6, i32::MIN)
        );

        let error = result.point_from_top_left(i32::MAX, 0).expect_err("x");
        assert!(error.to_string().contains("overflow"), "{error}");

        let error = result.point_from_center(0, -2).expect_err("y");
        assert!(error.to_string().contains("overflow"), "{error}");
    }

    fn direct_best(screen: &ScreenCapture, image: &TemplateImage) -> Option<(u32, u32, u128)> {
        let max_x = screen.width - image.width;
        let max_y = screen.height - image.height;
        let mut best: Option<(u32, u32, u128)> = None;
        for y in 0..=max_y {
            for x in 0..=max_x {
                let mut ssd = 0u128;
                for template_y in 0..image.height {
                    for template_x in 0..image.width {
                        let screen_index = ((y + template_y) as usize * screen.width as usize
                            + (x + template_x) as usize)
                            * 4;
                        let template_index =
                            (template_y as usize * image.width as usize + template_x as usize) * 3;
                        for channel in 0..3 {
                            let delta = screen.pixels[screen_index + channel] as i32
                                - image.rgb[template_index + channel] as i32;
                            ssd += (delta * delta) as u128;
                        }
                    }
                }
                let replace = match best {
                    None => true,
                    Some((_, _, best_ssd)) => ssd < best_ssd,
                };
                if replace {
                    best = Some((x, y, ssd));
                }
            }
        }
        best
    }

    fn encode_png(width: u32, height: u32, color: png::ColorType, data: &[u8]) -> Vec<u8> {
        let mut encoded = Vec::new();
        let mut encoder = png::Encoder::new(&mut encoded, width, height);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(data).expect("png data");
        writer.finish().expect("png finish");
        encoded
    }

    fn encode_png16(data: &[u8]) -> Vec<u8> {
        let mut encoded = Vec::new();
        let mut encoder = png::Encoder::new(&mut encoded, 2, 1);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Sixteen);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(data).expect("png data");
        writer.finish().expect("png finish");
        encoded
    }
}
