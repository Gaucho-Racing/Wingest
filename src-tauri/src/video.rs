use livekit::webrtc::native::yuv_helper;
use livekit::webrtc::video_frame::I420Buffer;

use crate::capture::Frame;

fn even(v: f64) -> u32 {
    ((v as u32) & !1).max(2)
}

/// Converts a BGRA frame to I420 on a `canvas`-sized frame, scaled to fit and
/// centered on black, so a resized or oddly shaped window never changes the
/// output size.
pub fn to_canvas(frame: &Frame, canvas: (u32, u32)) -> I420Buffer {
    let mut full = I420Buffer::new(frame.width, frame.height);
    let (sy, su, sv) = full.strides();
    let (y, u, v) = full.data_mut();
    yuv_helper::argb_to_i420(
        &frame.data,
        frame.width * 4,
        y,
        sy,
        u,
        su,
        v,
        sv,
        frame.width as i32,
        frame.height as i32,
    );

    let scale = (f64::from(canvas.0) / f64::from(frame.width))
        .min(f64::from(canvas.1) / f64::from(frame.height));
    let fit = (
        even(f64::from(frame.width) * scale).min(canvas.0),
        even(f64::from(frame.height) * scale).min(canvas.1),
    );
    if fit == canvas {
        return if (frame.width, frame.height) == canvas {
            full
        } else {
            full.scale(canvas.0 as i32, canvas.1 as i32)
        };
    }

    let scaled = full.scale(fit.0 as i32, fit.1 as i32);
    let mut out = I420Buffer::new_black(canvas.0, canvas.1);
    let (x0, y0) = (((canvas.0 - fit.0) / 2) & !1, ((canvas.1 - fit.1) / 2) & !1);
    let (src_strides, dst_strides) = (scaled.strides(), out.strides());
    let (sy, su, sv) = scaled.data();
    let (dy, du, dv) = out.data_mut();
    blit(sy, src_strides.0, dy, dst_strides.0, (x0, y0), fit);
    let chroma = (fit.0.div_ceil(2), fit.1.div_ceil(2));
    blit(
        su,
        src_strides.1,
        du,
        dst_strides.1,
        (x0 / 2, y0 / 2),
        chroma,
    );
    blit(
        sv,
        src_strides.2,
        dv,
        dst_strides.2,
        (x0 / 2, y0 / 2),
        chroma,
    );
    out
}

fn blit(
    src: &[u8],
    src_stride: u32,
    dst: &mut [u8],
    dst_stride: u32,
    at: (u32, u32),
    size: (u32, u32),
) {
    let (w, h) = (size.0 as usize, size.1 as usize);
    for row in 0..h {
        let s = row * src_stride as usize;
        let d = (row + at.1 as usize) * dst_stride as usize + at.0 as usize;
        dst[d..d + w].copy_from_slice(&src[s..s + w]);
    }
}

/// Packs an I420 buffer's planes without stride padding, as raw yuv420p.
pub fn pack_yuv420p(buf: &I420Buffer, size: (u32, u32), out: &mut Vec<u8>) {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let (sy, su, sv) = buf.strides();
    let (y, u, v) = buf.data();
    out.clear();
    out.reserve(w * h + 2 * cw * ch);
    for (plane, stride, pw, ph) in [(y, sy, w, h), (u, su, cw, ch), (v, sv, cw, ch)] {
        for row in plane.chunks(stride as usize).take(ph) {
            out.extend_from_slice(&row[..pw]);
        }
    }
}

/// A black yuv420p frame, for the time before the first capture arrives.
pub fn black_yuv420p(size: (u32, u32)) -> Vec<u8> {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let luma = w * h;
    let chroma = w.div_ceil(2) * h.div_ceil(2);
    let mut out = vec![0u8; luma];
    out.resize(luma + 2 * chroma, 128);
    out
}
