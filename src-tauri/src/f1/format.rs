pub const HEADER_SIZE: usize = 29;

pub mod packet_id {
    pub const MOTION: u8 = 0;
    pub const SESSION: u8 = 1;
    pub const LAP_DATA: u8 = 2;
    pub const EVENT: u8 = 3;
    pub const PARTICIPANTS: u8 = 4;
    pub const CAR_SETUPS: u8 = 5;
    pub const CAR_TELEMETRY: u8 = 6;
    pub const CAR_STATUS: u8 = 7;
    pub const FINAL_CLASSIFICATION: u8 = 8;
    pub const LOBBY_INFO: u8 = 9;
    pub const CAR_DAMAGE: u8 = 10;
    pub const SESSION_HISTORY: u8 = 11;
    pub const TYRE_SETS: u8 = 12;
    pub const MOTION_EX: u8 = 13;
    pub const TIME_TRIAL: u8 = 14;
    pub const LAP_POSITIONS: u8 = 15;
    pub const CAR_TELEMETRY_2: u8 = 16;
}

const PACKET_SIZES_2025: [usize; 16] = [
    1349, 753, 1285, 45, 1284, 1133, 1352, 1239, 1042, 954, 1041, 1460, 231, 273, 101, 1131,
];

const PACKET_SIZES_2026: [usize; 17] = [
    1325, 926, 1399, 45, 1470, 1233, 1448, 1445, 1134, 1062, 1133, 1460, 231, 273, 104, 1231, 269,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    F1_25,
    F1_26,
}

impl Format {
    pub fn from_packet_format(packet_format: u16) -> Option<Self> {
        match packet_format {
            2025 => Some(Self::F1_25),
            2026 => Some(Self::F1_26),
            _ => None,
        }
    }

    pub fn packet_format(self) -> u16 {
        match self {
            Self::F1_25 => 2025,
            Self::F1_26 => 2026,
        }
    }

    pub fn car_count(self) -> usize {
        match self {
            Self::F1_25 => 22,
            Self::F1_26 => 24,
        }
    }

    pub fn packet_size(self, packet_id: u8) -> Option<usize> {
        let table: &[usize] = match self {
            Self::F1_25 => &PACKET_SIZES_2025,
            Self::F1_26 => &PACKET_SIZES_2026,
        };
        table.get(usize::from(packet_id)).copied()
    }

    pub(crate) fn motion_record_size(self) -> usize {
        match self {
            Self::F1_25 => 60,
            Self::F1_26 => 54,
        }
    }

    pub(crate) fn telemetry_record_size(self) -> usize {
        match self {
            Self::F1_25 => 60,
            Self::F1_26 => 59,
        }
    }

    pub(crate) fn status_record_size(self) -> usize {
        match self {
            Self::F1_25 => 55,
            Self::F1_26 => 59,
        }
    }

    pub(crate) fn lap_record_size(self) -> usize {
        57
    }

    pub(crate) fn damage_record_size(self) -> usize {
        46
    }

    pub(crate) fn telemetry2_record_size(self) -> usize {
        10
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_car_packet_sizes_match_record_layouts() {
        for format in [Format::F1_25, Format::F1_26] {
            let cars = format.car_count();
            let size = |id| format.packet_size(id).unwrap();
            assert_eq!(
                size(packet_id::MOTION),
                HEADER_SIZE + cars * format.motion_record_size()
            );
            assert_eq!(
                size(packet_id::LAP_DATA),
                HEADER_SIZE + cars * format.lap_record_size() + 2
            );
            assert_eq!(
                size(packet_id::CAR_TELEMETRY),
                HEADER_SIZE + cars * format.telemetry_record_size() + 3
            );
            assert_eq!(
                size(packet_id::CAR_STATUS),
                HEADER_SIZE + cars * format.status_record_size()
            );
            assert_eq!(
                size(packet_id::CAR_DAMAGE),
                HEADER_SIZE + cars * format.damage_record_size()
            );
        }
        assert_eq!(
            Format::F1_26.packet_size(packet_id::CAR_TELEMETRY_2),
            Some(HEADER_SIZE + 24 * Format::F1_26.telemetry2_record_size())
        );
        assert_eq!(Format::F1_25.packet_size(packet_id::CAR_TELEMETRY_2), None);
    }
}
