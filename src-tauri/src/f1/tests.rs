use std::collections::HashSet;

use super::*;

const SESSION_UID: u64 = 0x0123_4567_89ab_cdef;

struct Datagram {
    buf: Vec<u8>,
}

impl Datagram {
    fn new(packet_format: u16, packet_id: u8, player_car_index: u8, size: usize) -> Self {
        let mut datagram = Self { buf: vec![0; size] };
        datagram
            .put(0, &packet_format.to_le_bytes())
            .put(2, &[25, 1, 2, 1, packet_id])
            .put(7, &SESSION_UID.to_le_bytes())
            .put(15, &12.5f32.to_le_bytes())
            .put(19, &1000u32.to_le_bytes())
            .put(23, &1001u32.to_le_bytes())
            .put(27, &[player_car_index, 255]);
        datagram
    }

    fn sized(format: Format, packet_id: u8, player_car_index: u8) -> Self {
        let size = format.packet_size(packet_id).expect("known packet id");
        Self::new(format.packet_format(), packet_id, player_car_index, size)
    }

    fn put(&mut self, offset: usize, bytes: &[u8]) -> &mut Self {
        self.buf[offset..offset + bytes.len()].copy_from_slice(bytes);
        self
    }

    fn u8(&mut self, offset: usize, value: u8) -> &mut Self {
        self.put(offset, &[value])
    }

    fn i8(&mut self, offset: usize, value: i8) -> &mut Self {
        self.put(offset, &value.to_le_bytes())
    }

    fn u16(&mut self, offset: usize, value: u16) -> &mut Self {
        self.put(offset, &value.to_le_bytes())
    }

    fn i16(&mut self, offset: usize, value: i16) -> &mut Self {
        self.put(offset, &value.to_le_bytes())
    }

    fn u32(&mut self, offset: usize, value: u32) -> &mut Self {
        self.put(offset, &value.to_le_bytes())
    }

    fn f32(&mut self, offset: usize, value: f32) -> &mut Self {
        self.put(offset, &value.to_le_bytes())
    }

    fn decode(&self) -> (Header, Packet) {
        decode(&self.buf).expect("datagram decodes")
    }
}

fn record_offset(index: u8, record_size: usize) -> usize {
    HEADER_SIZE + usize::from(index) * record_size
}

fn collect(packet: &Packet) -> Vec<Reading> {
    let mut out = Vec::new();
    readings(packet, &mut out);
    out
}

fn value_of(readings: &[Reading], name: &str) -> f64 {
    readings
        .iter()
        .find(|reading| reading.name == name)
        .unwrap_or_else(|| panic!("missing reading {name}"))
        .value
}

fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-4,
        "expected {expected}, got {actual}"
    );
}

fn is_valid_signal_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name.split('.').all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
}

fn assert_readings_well_formed(readings: &[Reading]) {
    let mut seen = HashSet::new();
    for reading in readings {
        assert!(
            is_valid_signal_name(reading.name),
            "invalid name {}",
            reading.name
        );
        assert!(
            reading.name.starts_with("f1."),
            "unprefixed {}",
            reading.name
        );
        assert!(reading.value.is_finite(), "non-finite {}", reading.name);
        assert!(seen.insert(reading.name), "duplicate {}", reading.name);
    }
}

#[test]
fn signal_name_matcher_follows_mapache_rules() {
    assert!(is_valid_signal_name("f1.telemetry.speed"));
    assert!(is_valid_signal_name("a_1.b2"));
    assert!(!is_valid_signal_name("f1..speed"));
    assert!(!is_valid_signal_name(".speed"));
    assert!(!is_valid_signal_name("f1.speed."));
    assert!(!is_valid_signal_name("F1.speed"));
    assert!(!is_valid_signal_name("f1.speed-x"));
    assert!(!is_valid_signal_name(&"a".repeat(129)));
}

#[test]
fn decodes_header_fields() {
    let datagram = Datagram::sized(Format::F1_25, packet_id::CAR_DAMAGE, 4);
    let header = decode_header(&datagram.buf).unwrap();
    assert_eq!(header.packet_format, 2025);
    assert_eq!(header.game_year, 25);
    assert_eq!(header.game_major_version, 1);
    assert_eq!(header.game_minor_version, 2);
    assert_eq!(header.packet_version, 1);
    assert_eq!(header.packet_id, packet_id::CAR_DAMAGE);
    assert_eq!(header.session_uid, SESSION_UID);
    assert_eq!(header.session_time, 12.5);
    assert_eq!(header.frame_identifier, 1000);
    assert_eq!(header.overall_frame_identifier, 1001);
    assert_eq!(header.player_car_index, 4);
    assert_eq!(header.secondary_player_car_index, 255);
    assert_eq!(session_uid(&datagram.buf), Ok(SESSION_UID));
}

fn fill_telemetry_record(d: &mut Datagram, base: usize, format: Format) {
    d.u16(base, 287)
        .f32(base + 2, 0.75)
        .f32(base + 6, -0.25)
        .f32(base + 10, 0.1)
        .u8(base + 14, 20)
        .i8(base + 15, 7)
        .u16(base + 16, 11500)
        .u8(base + 18, 1)
        .u8(base + 19, 88)
        .u16(base + 20, 0x3fff)
        .u16(base + 22, 800)
        .u16(base + 24, 810)
        .u16(base + 26, 900)
        .u16(base + 28, 910)
        .put(base + 30, &[95, 96, 97, 98])
        .put(base + 34, &[100, 101, 102, 103]);
    let pressures_offset = match format {
        Format::F1_25 => {
            d.u16(base + 38, 105);
            base + 40
        }
        Format::F1_26 => {
            d.u8(base + 38, 105);
            base + 39
        }
    };
    d.f32(pressures_offset, 21.5)
        .f32(pressures_offset + 4, 21.6)
        .f32(pressures_offset + 8, 23.0)
        .f32(pressures_offset + 12, 23.1)
        .put(pressures_offset + 16, &[0, 1, 2, 3]);
}

#[test]
fn decodes_car_telemetry_for_player_in_both_formats() {
    for (format, player, record_size, trailer) in [
        (Format::F1_25, 5u8, 60usize, 1349usize),
        (Format::F1_26, 23u8, 59usize, 1445usize),
    ] {
        let mut d = Datagram::sized(format, packet_id::CAR_TELEMETRY, player);
        d.u16(record_offset(0, record_size), 999);
        fill_telemetry_record(&mut d, record_offset(player, record_size), format);
        d.u8(trailer, 3).u8(trailer + 1, 255).i8(trailer + 2, 8);

        let (header, packet) = d.decode();
        assert_eq!(header.player_car_index, player);
        let Packet::CarTelemetry(t) = &packet else {
            panic!("expected car telemetry, got {packet:?}");
        };
        assert_eq!(t.speed, 287);
        assert_eq!(t.gear, 7);
        assert_eq!(t.engine_rpm, 11500);
        assert_eq!(t.brakes_temperature, [800, 810, 900, 910]);
        assert_eq!(t.engine_temperature, 105);
        assert_eq!(t.tyres_pressure, [21.5, 21.6, 23.0, 23.1]);
        assert_eq!(t.surface_type, [0, 1, 2, 3]);
        assert_eq!(t.mfd_panel_index, 3);
        assert_eq!(t.suggested_gear, 8);

        let r = collect(&packet);
        assert_readings_well_formed(&r);
        assert_eq!(value_of(&r, "f1.telemetry.speed"), 287.0);
        assert_close(value_of(&r, "f1.telemetry.throttle"), 0.75);
        assert_close(value_of(&r, "f1.telemetry.steer"), -0.25);
        assert_close(value_of(&r, "f1.telemetry.brake"), 0.1);
        assert_eq!(value_of(&r, "f1.telemetry.clutch"), 20.0);
        assert_eq!(value_of(&r, "f1.telemetry.gear"), 7.0);
        assert_eq!(value_of(&r, "f1.telemetry.engine_rpm"), 11500.0);
        assert_eq!(value_of(&r, "f1.telemetry.drs"), 1.0);
        assert_eq!(value_of(&r, "f1.telemetry.rev_lights_percent"), 88.0);
        assert_eq!(value_of(&r, "f1.telemetry.rev_lights_bit_value"), 16383.0);
        assert_eq!(value_of(&r, "f1.telemetry.brake_temperature.rl"), 800.0);
        assert_eq!(value_of(&r, "f1.telemetry.brake_temperature.fr"), 910.0);
        assert_eq!(
            value_of(&r, "f1.telemetry.tyre_surface_temperature.rr"),
            96.0
        );
        assert_eq!(
            value_of(&r, "f1.telemetry.tyre_inner_temperature.fl"),
            102.0
        );
        assert_eq!(value_of(&r, "f1.telemetry.engine_temperature"), 105.0);
        assert_close(value_of(&r, "f1.telemetry.tyre_pressure.fl"), 23.0);
        assert_eq!(value_of(&r, "f1.telemetry.surface_type.fr"), 3.0);
        assert_eq!(value_of(&r, "f1.telemetry.mfd_panel_index"), 3.0);
        assert_eq!(value_of(&r, "f1.telemetry.suggested_gear"), 8.0);
    }
}

#[test]
fn skips_non_finite_values() {
    let mut d = Datagram::sized(Format::F1_25, packet_id::CAR_TELEMETRY, 1);
    let base = record_offset(1, 60);
    d.f32(base + 2, f32::NAN).f32(base + 6, f32::INFINITY);
    let r = collect(&d.decode().1);
    assert_readings_well_formed(&r);
    assert!(r.iter().all(|x| x.name != "f1.telemetry.throttle"));
    assert!(r.iter().all(|x| x.name != "f1.telemetry.steer"));
    assert!(r.iter().any(|x| x.name == "f1.telemetry.brake"));
}

#[test]
fn decodes_lap_data_for_player_in_both_formats() {
    for (format, player) in [(Format::F1_25, 3u8), (Format::F1_26, 22u8)] {
        let mut d = Datagram::sized(format, packet_id::LAP_DATA, player);
        d.u32(record_offset(0, 57), 1);
        let base = record_offset(player, 57);
        d.u32(base, 83_456)
            .u32(base + 4, 41_234)
            .u16(base + 8, 2_345)
            .u8(base + 10, 1)
            .u16(base + 11, 28_100)
            .u16(base + 14, 750)
            .u16(base + 17, 5_500)
            .u8(base + 19, 1)
            .f32(base + 20, 1234.5)
            .f32(base + 24, 9876.5)
            .u8(base + 32, 4)
            .u8(base + 33, 12)
            .u8(base + 34, 1)
            .u8(base + 35, 2)
            .u8(base + 36, 2)
            .u8(base + 37, 1)
            .u16(base + 47, 21_500)
            .u16(base + 49, 2_400)
            .f32(base + 52, 331.25)
            .u8(base + 56, 9);

        let packet = d.decode().1;
        let Packet::LapData(lap) = &packet else {
            panic!("expected lap data, got {packet:?}");
        };
        assert_eq!(lap.last_lap_time_ms, 83_456);
        assert_eq!(lap.car_position, 4);

        let r = collect(&packet);
        assert_readings_well_formed(&r);
        assert_close(value_of(&r, "f1.lap.last_lap_time"), 83.456);
        assert_close(value_of(&r, "f1.lap.current_lap_time"), 41.234);
        assert_close(value_of(&r, "f1.lap.sector1_time"), 62.345);
        assert_close(value_of(&r, "f1.lap.sector2_time"), 28.1);
        assert_close(value_of(&r, "f1.lap.delta_to_car_in_front"), 0.75);
        assert_close(value_of(&r, "f1.lap.delta_to_race_leader"), 65.5);
        assert_close(value_of(&r, "f1.lap.lap_distance"), 1234.5);
        assert_close(value_of(&r, "f1.lap.total_distance"), 9876.5);
        assert_eq!(value_of(&r, "f1.lap.position"), 4.0);
        assert_eq!(value_of(&r, "f1.lap.current_lap_num"), 12.0);
        assert_eq!(value_of(&r, "f1.lap.pit_status"), 1.0);
        assert_eq!(value_of(&r, "f1.lap.num_pit_stops"), 2.0);
        assert_eq!(value_of(&r, "f1.lap.sector"), 2.0);
        assert_eq!(value_of(&r, "f1.lap.current_lap_invalid"), 1.0);
        assert_close(value_of(&r, "f1.lap.pit_lane_time_in_lane"), 21.5);
        assert_close(value_of(&r, "f1.lap.pit_stop_timer"), 2.4);
        assert_close(value_of(&r, "f1.lap.speed_trap_fastest_speed"), 331.25);
        assert_eq!(value_of(&r, "f1.lap.speed_trap_fastest_lap"), 9.0);
    }
}

#[test]
fn decodes_motion_with_float_g_forces_in_2025() {
    let player = 2;
    let mut d = Datagram::sized(Format::F1_25, packet_id::MOTION, player);
    let base = record_offset(player, 60);
    d.f32(base, 100.5)
        .f32(base + 4, -2.0)
        .f32(base + 8, 300.25)
        .f32(base + 12, 50.0)
        .i16(base + 24, 32767)
        .i16(base + 30, -32767)
        .f32(base + 36, 2.5)
        .f32(base + 40, -1.25)
        .f32(base + 44, 1.0)
        .f32(base + 48, 0.5)
        .f32(base + 52, 0.01)
        .f32(base + 56, -0.02);

    let packet = d.decode().1;
    let r = collect(&packet);
    assert_readings_well_formed(&r);
    assert_close(value_of(&r, "f1.motion.world_position_x"), 100.5);
    assert_close(value_of(&r, "f1.motion.world_position_y"), -2.0);
    assert_close(value_of(&r, "f1.motion.world_position_z"), 300.25);
    assert_close(value_of(&r, "f1.motion.world_velocity_x"), 50.0);
    assert_close(value_of(&r, "f1.motion.world_forward_dir_x"), 1.0);
    assert_close(value_of(&r, "f1.motion.world_right_dir_x"), -1.0);
    assert_close(value_of(&r, "f1.motion.g_force_lateral"), 2.5);
    assert_close(value_of(&r, "f1.motion.g_force_longitudinal"), -1.25);
    assert_close(value_of(&r, "f1.motion.g_force_vertical"), 1.0);
    assert_close(value_of(&r, "f1.motion.yaw"), 0.5);
    assert_close(value_of(&r, "f1.motion.pitch"), 0.01);
    assert_close(value_of(&r, "f1.motion.roll"), -0.02);
}

#[test]
fn decodes_motion_with_quantised_g_forces_in_2026() {
    let player = 23;
    let mut d = Datagram::sized(Format::F1_26, packet_id::MOTION, player);
    let base = record_offset(player, 54);
    d.f32(base, 7.0)
        .i16(base + 36, 1500)
        .i16(base + 38, -3250)
        .i16(base + 40, 1000)
        .f32(base + 42, -1.5)
        .f32(base + 46, 0.03)
        .f32(base + 50, 0.04);

    let packet = d.decode().1;
    let Packet::Motion(motion) = &packet else {
        panic!("expected motion, got {packet:?}");
    };
    assert_eq!(motion.g_force_lateral, 1.5);
    let r = collect(&packet);
    assert_readings_well_formed(&r);
    assert_close(value_of(&r, "f1.motion.world_position_x"), 7.0);
    assert_close(value_of(&r, "f1.motion.g_force_lateral"), 1.5);
    assert_close(value_of(&r, "f1.motion.g_force_longitudinal"), -3.25);
    assert_close(value_of(&r, "f1.motion.g_force_vertical"), 1.0);
    assert_close(value_of(&r, "f1.motion.yaw"), -1.5);
    assert_close(value_of(&r, "f1.motion.pitch"), 0.03);
    assert_close(value_of(&r, "f1.motion.roll"), 0.04);
}

#[test]
fn decodes_car_status_in_both_formats() {
    for (format, player, record_size) in [(Format::F1_25, 7u8, 55usize), (Format::F1_26, 20, 59)] {
        let mut d = Datagram::sized(format, packet_id::CAR_STATUS, player);
        let base = record_offset(player, record_size);
        d.u8(base, 2)
            .u8(base + 3, 56)
            .u8(base + 4, 1)
            .f32(base + 5, 42.5)
            .f32(base + 9, 110.0)
            .f32(base + 13, 3.25)
            .u16(base + 17, 13000)
            .u8(base + 22, 1)
            .u16(base + 23, 150)
            .u8(base + 25, 18)
            .u8(base + 26, 16)
            .u8(base + 27, 11)
            .i8(base + 28, -1)
            .f32(base + 29, 560_000.0)
            .f32(base + 37, 3_500_000.0)
            .u8(base + 41, 2)
            .f32(base + 42, 1000.0)
            .f32(base + 46, 2000.0);
        match format {
            Format::F1_25 => {
                d.f32(base + 50, 400_000.0).u8(base + 54, 1);
            }
            Format::F1_26 => {
                d.f32(base + 50, 4_000_000.0)
                    .f32(base + 54, 400_000.0)
                    .u8(base + 58, 1);
            }
        }

        let packet = d.decode().1;
        let Packet::CarStatus(status) = &packet else {
            panic!("expected car status, got {packet:?}");
        };
        assert_eq!(
            status.ers_harvest_limit_per_lap,
            (format == Format::F1_26).then_some(4_000_000.0)
        );

        let r = collect(&packet);
        assert_readings_well_formed(&r);
        assert_eq!(value_of(&r, "f1.status.traction_control"), 2.0);
        assert_eq!(value_of(&r, "f1.status.front_brake_bias"), 56.0);
        assert_eq!(value_of(&r, "f1.status.pit_limiter_status"), 1.0);
        assert_close(value_of(&r, "f1.status.fuel_in_tank"), 42.5);
        assert_close(value_of(&r, "f1.status.fuel_capacity"), 110.0);
        assert_close(value_of(&r, "f1.status.fuel_remaining_laps"), 3.25);
        assert_eq!(value_of(&r, "f1.status.max_rpm"), 13000.0);
        assert_eq!(value_of(&r, "f1.status.drs_allowed"), 1.0);
        assert_eq!(value_of(&r, "f1.status.drs_activation_distance"), 150.0);
        assert_eq!(value_of(&r, "f1.status.tyre_compound_actual"), 18.0);
        assert_eq!(value_of(&r, "f1.status.tyre_compound_visual"), 16.0);
        assert_eq!(value_of(&r, "f1.status.tyre_age_laps"), 11.0);
        assert_eq!(value_of(&r, "f1.status.vehicle_fia_flags"), -1.0);
        assert_close(value_of(&r, "f1.status.engine_power_ice"), 560_000.0);
        assert_close(value_of(&r, "f1.status.ers_store_energy"), 3_500_000.0);
        assert_eq!(value_of(&r, "f1.status.ers_deploy_mode"), 2.0);
        assert_close(
            value_of(&r, "f1.status.ers_harvested_this_lap_mguk"),
            1000.0,
        );
        assert_close(
            value_of(&r, "f1.status.ers_harvested_this_lap_mguh"),
            2000.0,
        );
        assert_close(value_of(&r, "f1.status.ers_deployed_this_lap"), 400_000.0);
        assert_eq!(value_of(&r, "f1.status.network_paused"), 1.0);
        assert_eq!(
            r.iter()
                .any(|x| x.name == "f1.status.ers_harvest_limit_per_lap"),
            format == Format::F1_26
        );
    }
}

#[test]
fn decodes_session_in_both_formats() {
    for format in [Format::F1_25, Format::F1_26] {
        let mut d = Datagram::sized(format, packet_id::SESSION, 0);
        d.u8(29, 3)
            .i8(30, -4)
            .i8(31, 18)
            .u8(32, 57)
            .u16(33, 5412)
            .u8(35, 15)
            .i8(36, 10)
            .u16(38, 3599)
            .u16(40, 7200)
            .u8(42, 80)
            .u8(153, 2)
            .u8(669, 95)
            .u8(694, 3)
            .u32(696, 840)
            .u8(705, 1)
            .f32(745, 1800.5)
            .f32(749, 3600.25);
        if format == Format::F1_26 {
            d.u8(753, 1).u8(884, 3).f32(917, 0.215);
        }

        let packet = d.decode().1;
        let Packet::Session(session) = &packet else {
            panic!("expected session, got {packet:?}");
        };
        assert_eq!(session.season_pack.is_some(), format == Format::F1_26);

        let r = collect(&packet);
        assert_readings_well_formed(&r);
        assert_eq!(value_of(&r, "f1.session.weather"), 3.0);
        assert_eq!(value_of(&r, "f1.session.track_temperature"), -4.0);
        assert_eq!(value_of(&r, "f1.session.air_temperature"), 18.0);
        assert_eq!(value_of(&r, "f1.session.total_laps"), 57.0);
        assert_eq!(value_of(&r, "f1.session.track_length"), 5412.0);
        assert_eq!(value_of(&r, "f1.session.session_type"), 15.0);
        assert_eq!(value_of(&r, "f1.session.track_id"), 10.0);
        assert_eq!(value_of(&r, "f1.session.time_left"), 3599.0);
        assert_eq!(value_of(&r, "f1.session.duration"), 7200.0);
        assert_eq!(value_of(&r, "f1.session.pit_speed_limit"), 80.0);
        assert_eq!(value_of(&r, "f1.session.safety_car_status"), 2.0);
        assert_eq!(value_of(&r, "f1.session.ai_difficulty"), 95.0);
        assert_eq!(value_of(&r, "f1.session.game_mode"), 3.0);
        assert_eq!(value_of(&r, "f1.session.time_of_day"), 840.0);
        assert_eq!(value_of(&r, "f1.session.num_safety_car_periods"), 1.0);
        assert_close(
            value_of(&r, "f1.session.sector2_lap_distance_start"),
            1800.5,
        );
        assert_close(
            value_of(&r, "f1.session.sector3_lap_distance_start"),
            3600.25,
        );
        if format == Format::F1_26 {
            assert_eq!(value_of(&r, "f1.session.active_aero_track_status"), 1.0);
            assert_eq!(value_of(&r, "f1.session.num_drs_zones"), 3.0);
            assert_close(value_of(&r, "f1.session.start_reaction_time"), 0.215);
        }
    }
}

#[test]
fn decodes_car_damage_and_motion_ex() {
    for format in [Format::F1_25, Format::F1_26] {
        let player = 9;
        let mut d = Datagram::sized(format, packet_id::CAR_DAMAGE, player);
        let base = record_offset(player, 46);
        d.f32(base, 12.5)
            .f32(base + 12, 30.0)
            .u8(base + 28, 40)
            .u8(base + 36, 5)
            .u8(base + 45, 1);
        let r = collect(&d.decode().1);
        assert_readings_well_formed(&r);
        assert_close(value_of(&r, "f1.damage.tyre_wear.rl"), 12.5);
        assert_close(value_of(&r, "f1.damage.tyre_wear.fr"), 30.0);
        assert_eq!(value_of(&r, "f1.damage.front_left_wing"), 40.0);
        assert_eq!(value_of(&r, "f1.damage.gearbox"), 5.0);
        assert_eq!(value_of(&r, "f1.damage.engine_seized"), 1.0);

        let mut d = Datagram::sized(format, packet_id::MOTION_EX, player);
        d.f32(29, 0.011)
            .f32(77 + 12, 85.5)
            .f32(93 + 4, -0.05)
            .f32(161, 1.0)
            .f32(165, 2.0)
            .f32(169, 80.0)
            .f32(257 + 12, 0.002);
        let r = collect(&d.decode().1);
        assert_readings_well_formed(&r);
        assert_close(value_of(&r, "f1.motion_ex.suspension_position.rl"), 0.011);
        assert_close(value_of(&r, "f1.motion_ex.wheel_speed.fr"), 85.5);
        assert_close(value_of(&r, "f1.motion_ex.wheel_slip_ratio.rr"), -0.05);
        assert_close(value_of(&r, "f1.motion_ex.local_velocity_x"), 1.0);
        assert_close(value_of(&r, "f1.motion_ex.local_velocity_y"), 2.0);
        assert_close(value_of(&r, "f1.motion_ex.local_velocity_z"), 80.0);
        assert_close(value_of(&r, "f1.motion_ex.wheel_camber_gain.fr"), 0.002);
    }
}

#[test]
fn decodes_car_telemetry_2_only_in_2026() {
    let player = 11;
    let mut d = Datagram::sized(Format::F1_26, packet_id::CAR_TELEMETRY_2, player);
    let base = record_offset(player, 10);
    d.u8(base, 1)
        .u8(base + 1, 1)
        .u16(base + 2, 320)
        .u8(base + 4, 1)
        .u8(base + 5, 0)
        .u16(base + 6, 45)
        .u8(base + 8, 1)
        .u8(base + 9, 0);
    let packet = d.decode().1;
    let r = collect(&packet);
    assert_readings_well_formed(&r);
    assert_eq!(r.len(), 8);
    assert_eq!(
        value_of(&r, "f1.telemetry2.active_aero_activation_distance"),
        320.0
    );
    assert_eq!(
        value_of(&r, "f1.telemetry2.overtake_activation_distance"),
        45.0
    );
    assert_eq!(value_of(&r, "f1.telemetry2.regulations_2026"), 1.0);

    let d = Datagram::new(2025, packet_id::CAR_TELEMETRY_2, 0, 269);
    assert_eq!(d.decode().1, Packet::Other { id: 16 });
}

#[test]
fn decodes_events() {
    for format in [Format::F1_25, Format::F1_26] {
        let mut d = Datagram::sized(format, packet_id::EVENT, 0);
        d.put(29, b"BUTN").u32(33, 0x0000_1004);
        let packet = d.decode().1;
        let r = collect(&packet);
        assert_readings_well_formed(&r);
        assert_eq!(value_of(&r, "f1.event.button_status"), f64::from(0x1004u32));

        let mut d = Datagram::sized(format, packet_id::EVENT, 0);
        d.put(29, b"COLL").put(33, &[3, 8, 2]);
        let Packet::Event(event) = d.decode().1 else {
            panic!("expected event");
        };
        assert_eq!(
            event.details,
            EventDetails::Collision {
                vehicle1_idx: 3,
                vehicle2_idx: 8,
                severity: (format == Format::F1_26).then_some(2),
            }
        );

        let mut d = Datagram::sized(format, packet_id::EVENT, 0);
        d.put(29, b"ZZZZ");
        let Packet::Event(event) = d.decode().1 else {
            panic!("expected event");
        };
        assert_eq!(event.details, EventDetails::Unknown);
    }
}

#[test]
fn rejects_wrong_sizes() {
    let expected = 1352;
    let short = Datagram::new(2025, packet_id::CAR_TELEMETRY, 0, expected - 1);
    assert_eq!(
        decode(&short.buf),
        Err(DecodeError::Truncated {
            needed: expected,
            available: expected - 1
        })
    );

    let long = Datagram::new(2025, packet_id::CAR_TELEMETRY, 0, expected + 1);
    assert_eq!(
        decode(&long.buf),
        Err(DecodeError::WrongSize {
            packet_format: 2025,
            packet_id: packet_id::CAR_TELEMETRY,
            expected,
            actual: expected + 1
        })
    );

    let mismatched = Datagram::new(2026, packet_id::CAR_TELEMETRY, 0, expected);
    assert_eq!(
        decode(&mismatched.buf),
        Err(DecodeError::Truncated {
            needed: 1448,
            available: expected
        })
    );

    let mismatched = Datagram::new(2025, packet_id::CAR_STATUS, 0, 1445);
    assert!(matches!(
        decode(&mismatched.buf),
        Err(DecodeError::WrongSize { expected: 1239, .. })
    ));

    assert_eq!(
        decode(&[0u8; 10]),
        Err(DecodeError::Truncated {
            needed: HEADER_SIZE,
            available: 10
        })
    );
}

#[test]
fn accepts_every_known_size() {
    for format in [Format::F1_25, Format::F1_26] {
        for id in 0..=packet_id::CAR_TELEMETRY_2 {
            if let Some(size) = format.packet_size(id) {
                let d = Datagram::new(format.packet_format(), id, 0, size);
                assert!(decode(&d.buf).is_ok(), "{format:?} packet {id}");
            }
        }
    }
}

#[test]
fn rejects_unsupported_formats() {
    let d = Datagram::new(2024, packet_id::CAR_TELEMETRY, 0, 1352);
    assert_eq!(decode(&d.buf), Err(DecodeError::UnsupportedFormat(2024)));
    let d = Datagram::new(2023, packet_id::MOTION, 0, 1349);
    assert_eq!(decode(&d.buf), Err(DecodeError::UnsupportedFormat(2023)));
}

#[test]
fn rejects_player_index_beyond_car_count() {
    let d = Datagram::sized(Format::F1_25, packet_id::CAR_TELEMETRY, 22);
    assert_eq!(
        decode(&d.buf),
        Err(DecodeError::InvalidPlayerIndex {
            index: 22,
            car_count: 22
        })
    );
    let d = Datagram::sized(Format::F1_26, packet_id::LAP_DATA, 24);
    assert_eq!(
        decode(&d.buf),
        Err(DecodeError::InvalidPlayerIndex {
            index: 24,
            car_count: 24
        })
    );
    let d = Datagram::sized(Format::F1_26, packet_id::LAP_DATA, 23);
    assert!(decode(&d.buf).is_ok());
    let d = Datagram::sized(Format::F1_25, packet_id::SESSION, 255);
    assert!(matches!(decode(&d.buf), Ok((_, Packet::Session(_)))));
}

#[test]
fn unknown_packet_ids_pass_through() {
    let d = Datagram::new(2026, 42, 0, 100);
    assert_eq!(d.decode().1, Packet::Other { id: 42 });
    let d = Datagram::sized(Format::F1_25, packet_id::PARTICIPANTS, 0);
    assert_eq!(
        d.decode().1,
        Packet::Other {
            id: packet_id::PARTICIPANTS
        }
    );
}

#[test]
fn every_packet_emits_valid_unique_names() {
    for format in [Format::F1_25, Format::F1_26] {
        for id in 0..=packet_id::CAR_TELEMETRY_2 {
            let Some(size) = format.packet_size(id) else {
                continue;
            };
            let mut d = Datagram::new(format.packet_format(), id, 1, size);
            for byte in d.buf.iter_mut().skip(HEADER_SIZE) {
                *byte = 0x11;
            }
            let packet = d.decode().1;
            assert_readings_well_formed(&collect(&packet));
        }
        for code in [
            b"SSTA", b"SEND", b"DRSE", b"DRSD", b"CHQF", b"STLG", b"LGOT", b"RDFL", b"BUTN",
            b"SCAR", b"FLBK",
        ] {
            let mut d = Datagram::sized(format, packet_id::EVENT, 0);
            d.put(29, code);
            let r = collect(&d.decode().1);
            assert!(!r.is_empty(), "{}", String::from_utf8_lossy(code));
            assert_readings_well_formed(&r);
        }
    }
}

#[test]
fn arbitrary_bytes_never_panic() {
    let mut seed: u32 = 0x9e37_79b9;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    for format in [2025u16, 2026] {
        for id in 0..=20u8 {
            for len in (0..1500)
                .step_by(7)
                .chain([1325, 1349, 1352, 1448, 926, 753])
            {
                let mut buf: Vec<u8> = (0..len).map(|_| next() as u8).collect();
                if buf.len() >= 7 {
                    buf[..2].copy_from_slice(&format.to_le_bytes());
                    buf[6] = id;
                }
                if let Ok((_, packet)) = decode(&buf) {
                    let mut out = Vec::new();
                    readings(&packet, &mut out);
                    assert!(out.iter().all(|r| r.value.is_finite()));
                }
            }
        }
    }
}
