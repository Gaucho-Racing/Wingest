mod format;
mod packets;
mod reader;
mod signals;

#[cfg(test)]
mod tests;

use std::fmt;

pub use format::{Format, HEADER_SIZE, packet_id};
pub use packets::{
    CarDamage, CarStatus, CarTelemetry, CarTelemetry2, Event, EventDetails, Header, LapData,
    Motion, MotionEx, Packet, Session, SessionSeasonPack,
};
pub use signals::{Reading, readings};

use reader::Reader;

pub const DEFAULT_PORT: u16 = 20777;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    Truncated {
        needed: usize,
        available: usize,
    },
    WrongSize {
        packet_format: u16,
        packet_id: u8,
        expected: usize,
        actual: usize,
    },
    UnsupportedFormat(u16),
    InvalidPlayerIndex {
        index: u8,
        car_count: usize,
    },
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated { needed, available } => write!(
                f,
                "datagram truncated: needed {needed} bytes, got {available}"
            ),
            Self::WrongSize {
                packet_format,
                packet_id,
                expected,
                actual,
            } => write!(
                f,
                "packet {packet_id} (format {packet_format}) must be {expected} bytes, got {actual}"
            ),
            Self::UnsupportedFormat(format) => write!(f, "unsupported packet format {format}"),
            Self::InvalidPlayerIndex { index, car_count } => write!(
                f,
                "player car index {index} is out of range for {car_count} cars"
            ),
        }
    }
}

impl std::error::Error for DecodeError {}

pub fn decode_header(buf: &[u8]) -> Result<Header, DecodeError> {
    if buf.len() < HEADER_SIZE {
        return Err(DecodeError::Truncated {
            needed: HEADER_SIZE,
            available: buf.len(),
        });
    }
    Header::read(&mut Reader::new(buf))
}

pub fn session_uid(buf: &[u8]) -> Result<u64, DecodeError> {
    decode_header(buf).map(|header| header.session_uid)
}

pub fn decode(buf: &[u8]) -> Result<(Header, Packet), DecodeError> {
    let header = decode_header(buf)?;
    let format = Format::from_packet_format(header.packet_format)
        .ok_or(DecodeError::UnsupportedFormat(header.packet_format))?;

    let Some(expected) = format.packet_size(header.packet_id) else {
        return Ok((
            header,
            Packet::Other {
                id: header.packet_id,
            },
        ));
    };
    validate_size(&header, buf.len(), expected)?;

    let packet = decode_body(buf, &header, format)?;
    Ok((header, packet))
}

fn validate_size(header: &Header, actual: usize, expected: usize) -> Result<(), DecodeError> {
    if actual < expected {
        return Err(DecodeError::Truncated {
            needed: expected,
            available: actual,
        });
    }
    if actual > expected {
        return Err(DecodeError::WrongSize {
            packet_format: header.packet_format,
            packet_id: header.packet_id,
            expected,
            actual,
        });
    }
    Ok(())
}

fn decode_body(buf: &[u8], header: &Header, format: Format) -> Result<Packet, DecodeError> {
    let player_record = |record_size: usize| -> Result<Reader<'_>, DecodeError> {
        let index = usize::from(header.player_car_index);
        if index >= format.car_count() {
            return Err(DecodeError::InvalidPlayerIndex {
                index: header.player_car_index,
                car_count: format.car_count(),
            });
        }
        Reader::at(buf, HEADER_SIZE + index * record_size)
    };
    let after_records =
        |record_size: usize| Reader::at(buf, HEADER_SIZE + format.car_count() * record_size);
    let body = || Reader::at(buf, HEADER_SIZE);

    let packet = match header.packet_id {
        packet_id::MOTION => Packet::Motion(Motion::read(
            &mut player_record(format.motion_record_size())?,
            format,
        )?),
        packet_id::SESSION => Packet::Session(Session::read(&mut body()?, format)?),
        packet_id::LAP_DATA => Packet::LapData(LapData::read(&mut player_record(
            format.lap_record_size(),
        )?)?),
        packet_id::EVENT => Packet::Event(Event::read(&mut body()?, format)?),
        packet_id::CAR_TELEMETRY => {
            let record_size = format.telemetry_record_size();
            Packet::CarTelemetry(CarTelemetry::read(
                &mut player_record(record_size)?,
                &mut after_records(record_size)?,
                format,
            )?)
        }
        packet_id::CAR_STATUS => Packet::CarStatus(CarStatus::read(
            &mut player_record(format.status_record_size())?,
            format,
        )?),
        packet_id::CAR_DAMAGE => Packet::CarDamage(CarDamage::read(&mut player_record(
            format.damage_record_size(),
        )?)?),
        packet_id::MOTION_EX => Packet::MotionEx(MotionEx::read(&mut body()?)?),
        packet_id::CAR_TELEMETRY_2 => Packet::CarTelemetry2(CarTelemetry2::read(
            &mut player_record(format.telemetry2_record_size())?,
        )?),
        id => Packet::Other { id },
    };
    Ok(packet)
}
