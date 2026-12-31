use livekit::webrtc::native::yuv_helper;
use livekit::webrtc::video_frame::I420Buffer;

use crate::capture::Frame;

/// The largest even size that fits `max_edge` on the long side and keeps the
/// frame's aspect ratio. H.264 needs even dimensions for 4:2:0.
pub fn fit(width: u32, height: u32, max_edge: u32) -> (u32, u32) {
    let long = width.max(height).max(1);
    let scale = (f64::from(max_edge) / f64::from(long)).min(1.0);
    let even = |v: u32| ((f64::from(v) * scale) as u32 & !1).max(2);
    (even(width), even(height))
}

/// Converts a BGRA frame to I420 at `size`.
pub fn to_i420(frame: &Frame, size: (u32, u32)) -> I420Buffer {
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
    if (frame.width, frame.height) == size {
        full
    } else {
        full.scale(size.0 as i32, size.1 as i32)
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
