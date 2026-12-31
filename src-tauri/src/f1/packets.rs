use super::DecodeError;
use super::format::Format;
use super::reader::Reader;

const NORMALISED_VECTOR_SCALE: f32 = 32767.0;
const QUANTISED_G_FORCE_SCALE: f32 = 1000.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Header {
    pub packet_format: u16,
    pub game_year: u8,
    pub game_major_version: u8,
    pub game_minor_version: u8,
    pub packet_version: u8,
    pub packet_id: u8,
    pub session_uid: u64,
    pub session_time: f32,
    pub frame_identifier: u32,
    pub overall_frame_identifier: u32,
    pub player_car_index: u8,
    pub secondary_player_car_index: u8,
}

impl Header {
    pub(crate) fn read(reader: &mut Reader<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            packet_format: reader.u16()?,
            game_year: reader.u8()?,
            game_major_version: reader.u8()?,
            game_minor_version: reader.u8()?,
            packet_version: reader.u8()?,
            packet_id: reader.u8()?,
            session_uid: reader.u64()?,
            session_time: reader.f32()?,
            frame_identifier: reader.u32()?,
            overall_frame_identifier: reader.u32()?,
            player_car_index: reader.u8()?,
            secondary_player_car_index: reader.u8()?,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Packet {
    Motion(Motion),
    Session(Session),
    LapData(LapData),
    CarTelemetry(CarTelemetry),
    CarStatus(CarStatus),
    CarDamage(CarDamage),
    MotionEx(MotionEx),
    Event(Event),
    CarTelemetry2(CarTelemetry2),
    Other { id: u8 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    pub world_position: [f32; 3],
    pub world_velocity: [f32; 3],
    pub world_forward_dir: [f32; 3],
    pub world_right_dir: [f32; 3],
    pub g_force_lateral: f32,
    pub g_force_longitudinal: f32,
    pub g_force_vertical: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
}

impl Motion {
    pub(crate) fn read(reader: &mut Reader<'_>, format: Format) -> Result<Self, DecodeError> {
        let world_position = [reader.f32()?, reader.f32()?, reader.f32()?];
        let world_velocity = [reader.f32()?, reader.f32()?, reader.f32()?];
        let world_forward_dir = read_normalised_vector(reader)?;
        let world_right_dir = read_normalised_vector(reader)?;
        let mut g_force = || -> Result<f32, DecodeError> {
            match format {
                Format::F1_25 => reader.f32(),
                Format::F1_26 => Ok(f32::from(reader.i16()?) / QUANTISED_G_FORCE_SCALE),
            }
        };
        let g_force_lateral = g_force()?;
        let g_force_longitudinal = g_force()?;
        let g_force_vertical = g_force()?;
        Ok(Self {
            world_position,
            world_velocity,
            world_forward_dir,
            world_right_dir,
            g_force_lateral,
            g_force_longitudinal,
            g_force_vertical,
            yaw: reader.f32()?,
            pitch: reader.f32()?,
            roll: reader.f32()?,
        })
    }
}

fn read_normalised_vector(reader: &mut Reader<'_>) -> Result<[f32; 3], DecodeError> {
    let mut component =
        || -> Result<f32, DecodeError> { Ok(f32::from(reader.i16()?) / NORMALISED_VECTOR_SCALE) };
    Ok([component()?, component()?, component()?])
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Session {
    pub weather: u8,
    pub track_temperature: i8,
    pub air_temperature: i8,
    pub total_laps: u8,
    pub track_length: u16,
    pub session_type: u8,
    pub track_id: i8,
    pub formula: u8,
    pub session_time_left: u16,
    pub session_duration: u16,
    pub pit_speed_limit: u8,
    pub game_paused: u8,
    pub is_spectating: u8,
    pub spectator_car_index: u8,
    pub safety_car_status: u8,
    pub network_game: u8,
    pub forecast_accuracy: u8,
    pub ai_difficulty: u8,
    pub pit_stop_window_ideal_lap: u8,
    pub pit_stop_window_latest_lap: u8,
    pub pit_stop_rejoin_position: u8,
    pub game_mode: u8,
    pub rule_set: u8,
    pub time_of_day: u32,
    pub session_length: u8,
    pub num_safety_car_periods: u8,
    pub num_virtual_safety_car_periods: u8,
    pub num_red_flag_periods: u8,
    pub sector2_lap_distance_start: f32,
    pub sector3_lap_distance_start: f32,
    pub season_pack: Option<SessionSeasonPack>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SessionSeasonPack {
    pub active_aero_track_status: u8,
    pub num_active_aero_zones_full: u8,
    pub num_active_aero_zones_partial: u8,
    pub num_drs_zones: u8,
    pub start_reaction_time: f32,
}

const MARSHAL_ZONES_BYTES: usize = 21 * 5;
const WEATHER_FORECAST_BYTES: usize = 64 * 8;
const LINK_IDENTIFIERS_BYTES: usize = 3 * 4;
const ASSIST_SETTINGS_BYTES: usize = 9;
const UNIT_SETTINGS_BYTES: usize = 4;
const SESSION_RULE_SETTINGS_BYTES: usize = 24;
const WEEKEND_STRUCTURE_BYTES: usize = 1 + 12;
const ACTIVE_AERO_ZONES_BYTES: usize = 8 * 8;
const DRS_ZONES_BYTES: usize = 4 * 8;

impl Session {
    pub(crate) fn read(reader: &mut Reader<'_>, format: Format) -> Result<Self, DecodeError> {
        let weather = reader.u8()?;
        let track_temperature = reader.i8()?;
        let air_temperature = reader.i8()?;
        let total_laps = reader.u8()?;
        let track_length = reader.u16()?;
        let session_type = reader.u8()?;
        let track_id = reader.i8()?;
        let formula = reader.u8()?;
        let session_time_left = reader.u16()?;
        let session_duration = reader.u16()?;
        let pit_speed_limit = reader.u8()?;
        let game_paused = reader.u8()?;
        let is_spectating = reader.u8()?;
        let spectator_car_index = reader.u8()?;
        reader.skip(1)?;
        reader.skip(1 + MARSHAL_ZONES_BYTES)?;
        let safety_car_status = reader.u8()?;
        let network_game = reader.u8()?;
        reader.skip(1 + WEATHER_FORECAST_BYTES)?;
        let forecast_accuracy = reader.u8()?;
        let ai_difficulty = reader.u8()?;
        reader.skip(LINK_IDENTIFIERS_BYTES)?;
        let pit_stop_window_ideal_lap = reader.u8()?;
        let pit_stop_window_latest_lap = reader.u8()?;
        let pit_stop_rejoin_position = reader.u8()?;
        reader.skip(ASSIST_SETTINGS_BYTES)?;
        let game_mode = reader.u8()?;
        let rule_set = reader.u8()?;
        let time_of_day = reader.u32()?;
        let session_length = reader.u8()?;
        reader.skip(UNIT_SETTINGS_BYTES)?;
        let num_safety_car_periods = reader.u8()?;
        let num_virtual_safety_car_periods = reader.u8()?;
        let num_red_flag_periods = reader.u8()?;
        reader.skip(SESSION_RULE_SETTINGS_BYTES)?;
        reader.skip(WEEKEND_STRUCTURE_BYTES)?;
        let sector2_lap_distance_start = reader.f32()?;
        let sector3_lap_distance_start = reader.f32()?;
        let season_pack = match format {
            Format::F1_25 => None,
            Format::F1_26 => Some(SessionSeasonPack::read(reader)?),
        };
        Ok(Self {
            weather,
            track_temperature,
            air_temperature,
            total_laps,
            track_length,
            session_type,
            track_id,
            formula,
            session_time_left,
            session_duration,
            pit_speed_limit,
            game_paused,
            is_spectating,
            spectator_car_index,
            safety_car_status,
            network_game,
            forecast_accuracy,
            ai_difficulty,
            pit_stop_window_ideal_lap,
            pit_stop_window_latest_lap,
            pit_stop_rejoin_position,
            game_mode,
            rule_set,
            time_of_day,
            session_length,
            num_safety_car_periods,
            num_virtual_safety_car_periods,
            num_red_flag_periods,
            sector2_lap_distance_start,
            sector3_lap_distance_start,
            season_pack,
        })
    }
}

impl SessionSeasonPack {
    fn read(reader: &mut Reader<'_>) -> Result<Self, DecodeError> {
        let active_aero_track_status = reader.u8()?;
        let num_active_aero_zones_full = reader.u8()?;
        reader.skip(ACTIVE_AERO_ZONES_BYTES)?;
        let num_active_aero_zones_partial = reader.u8()?;
        reader.skip(ACTIVE_AERO_ZONES_BYTES)?;
        let num_drs_zones = reader.u8()?;
        reader.skip(DRS_ZONES_BYTES)?;
        let start_reaction_time = reader.f32()?;
        Ok(Self {
            active_aero_track_status,
            num_active_aero_zones_full,
            num_active_aero_zones_partial,
            num_drs_zones,
            start_reaction_time,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LapData {
    pub last_lap_time_ms: u32,
    pub current_lap_time_ms: u32,
    pub sector1_time_ms_part: u16,
    pub sector1_time_minutes_part: u8,
    pub sector2_time_ms_part: u16,
    pub sector2_time_minutes_part: u8,
    pub delta_to_car_in_front_ms_part: u16,
    pub delta_to_car_in_front_minutes_part: u8,
    pub delta_to_race_leader_ms_part: u16,
    pub delta_to_race_leader_minutes_part: u8,
    pub lap_distance: f32,
    pub total_distance: f32,
    pub safety_car_delta: f32,
    pub car_position: u8,
    pub current_lap_num: u8,
    pub pit_status: u8,
    pub num_pit_stops: u8,
    pub sector: u8,
    pub current_lap_invalid: u8,
    pub penalties: u8,
    pub total_warnings: u8,
    pub corner_cutting_warnings: u8,
    pub num_unserved_drive_through_pens: u8,
    pub num_unserved_stop_go_pens: u8,
    pub grid_position: u8,
    pub driver_status: u8,
    pub result_status: u8,
    pub pit_lane_timer_active: u8,
    pub pit_lane_time_in_lane_ms: u16,
    pub pit_stop_timer_ms: u16,
    pub pit_stop_should_serve_pen: u8,
    pub speed_trap_fastest_speed: f32,
    pub speed_trap_fastest_lap: u8,
}

impl LapData {
    pub(crate) fn read(reader: &mut Reader<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            last_lap_time_ms: reader.u32()?,
            current_lap_time_ms: reader.u32()?,
            sector1_time_ms_part: reader.u16()?,
            sector1_time_minutes_part: reader.u8()?,
            sector2_time_ms_part: reader.u16()?,
            sector2_time_minutes_part: reader.u8()?,
            delta_to_car_in_front_ms_part: reader.u16()?,
            delta_to_car_in_front_minutes_part: reader.u8()?,
            delta_to_race_leader_ms_part: reader.u16()?,
            delta_to_race_leader_minutes_part: reader.u8()?,
            lap_distance: reader.f32()?,
            total_distance: reader.f32()?,
            safety_car_delta: reader.f32()?,
            car_position: reader.u8()?,
            current_lap_num: reader.u8()?,
            pit_status: reader.u8()?,
            num_pit_stops: reader.u8()?,
            sector: reader.u8()?,
            current_lap_invalid: reader.u8()?,
            penalties: reader.u8()?,
            total_warnings: reader.u8()?,
            corner_cutting_warnings: reader.u8()?,
            num_unserved_drive_through_pens: reader.u8()?,
            num_unserved_stop_go_pens: reader.u8()?,
            grid_position: reader.u8()?,
            driver_status: reader.u8()?,
            result_status: reader.u8()?,
            pit_lane_timer_active: reader.u8()?,
            pit_lane_time_in_lane_ms: reader.u16()?,
            pit_stop_timer_ms: reader.u16()?,
            pit_stop_should_serve_pen: reader.u8()?,
            speed_trap_fastest_speed: reader.f32()?,
            speed_trap_fastest_lap: reader.u8()?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarTelemetry {
    pub speed: u16,
    pub throttle: f32,
    pub steer: f32,
    pub brake: f32,
    pub clutch: u8,
    pub gear: i8,
    pub engine_rpm: u16,
    pub drs: u8,
    pub rev_lights_percent: u8,
    pub rev_lights_bit_value: u16,
    pub brakes_temperature: [u16; 4],
    pub tyres_surface_temperature: [u8; 4],
    pub tyres_inner_temperature: [u8; 4],
    pub engine_temperature: u16,
    pub tyres_pressure: [f32; 4],
    pub surface_type: [u8; 4],
    pub mfd_panel_index: u8,
    pub suggested_gear: i8,
}

impl CarTelemetry {
    pub(crate) fn read(
        record: &mut Reader<'_>,
        trailer: &mut Reader<'_>,
        format: Format,
    ) -> Result<Self, DecodeError> {
        let speed = record.u16()?;
        let throttle = record.f32()?;
        let steer = record.f32()?;
        let brake = record.f32()?;
        let clutch = record.u8()?;
        let gear = record.i8()?;
        let engine_rpm = record.u16()?;
        let drs = record.u8()?;
        let rev_lights_percent = record.u8()?;
        let rev_lights_bit_value = record.u16()?;
        let brakes_temperature = record.u16x4()?;
        let tyres_surface_temperature = record.u8x4()?;
        let tyres_inner_temperature = record.u8x4()?;
        let engine_temperature = match format {
            Format::F1_25 => record.u16()?,
            Format::F1_26 => u16::from(record.u8()?),
        };
        let tyres_pressure = record.f32x4()?;
        let surface_type = record.u8x4()?;
        let mfd_panel_index = trailer.u8()?;
        trailer.skip(1)?;
        let suggested_gear = trailer.i8()?;
        Ok(Self {
            speed,
            throttle,
            steer,
            brake,
            clutch,
            gear,
            engine_rpm,
            drs,
            rev_lights_percent,
            rev_lights_bit_value,
            brakes_temperature,
            tyres_surface_temperature,
            tyres_inner_temperature,
            engine_temperature,
            tyres_pressure,
            surface_type,
            mfd_panel_index,
            suggested_gear,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarStatus {
    pub traction_control: u8,
    pub anti_lock_brakes: u8,
    pub fuel_mix: u8,
    pub front_brake_bias: u8,
    pub pit_limiter_status: u8,
    pub fuel_in_tank: f32,
    pub fuel_capacity: f32,
    pub fuel_remaining_laps: f32,
    pub max_rpm: u16,
    pub idle_rpm: u16,
    pub max_gears: u8,
    pub drs_allowed: u8,
    pub drs_activation_distance: u16,
    pub actual_tyre_compound: u8,
    pub visual_tyre_compound: u8,
    pub tyres_age_laps: u8,
    pub vehicle_fia_flags: i8,
    pub engine_power_ice: f32,
    pub engine_power_mguk: f32,
    pub ers_store_energy: f32,
    pub ers_deploy_mode: u8,
    pub ers_harvested_this_lap_mguk: f32,
    pub ers_harvested_this_lap_mguh: f32,
    pub ers_harvest_limit_per_lap: Option<f32>,
    pub ers_deployed_this_lap: f32,
    pub network_paused: u8,
}

impl CarStatus {
    pub(crate) fn read(reader: &mut Reader<'_>, format: Format) -> Result<Self, DecodeError> {
        let traction_control = reader.u8()?;
        let anti_lock_brakes = reader.u8()?;
        let fuel_mix = reader.u8()?;
        let front_brake_bias = reader.u8()?;
        let pit_limiter_status = reader.u8()?;
        let fuel_in_tank = reader.f32()?;
        let fuel_capacity = reader.f32()?;
        let fuel_remaining_laps = reader.f32()?;
        let max_rpm = reader.u16()?;
        let idle_rpm = reader.u16()?;
        let max_gears = reader.u8()?;
        let drs_allowed = reader.u8()?;
        let drs_activation_distance = reader.u16()?;
        let actual_tyre_compound = reader.u8()?;
        let visual_tyre_compound = reader.u8()?;
        let tyres_age_laps = reader.u8()?;
        let vehicle_fia_flags = reader.i8()?;
        let engine_power_ice = reader.f32()?;
        let engine_power_mguk = reader.f32()?;
        let ers_store_energy = reader.f32()?;
        let ers_deploy_mode = reader.u8()?;
        let ers_harvested_this_lap_mguk = reader.f32()?;
        let ers_harvested_this_lap_mguh = reader.f32()?;
        let ers_harvest_limit_per_lap = match format {
            Format::F1_25 => None,
            Format::F1_26 => Some(reader.f32()?),
        };
        let ers_deployed_this_lap = reader.f32()?;
        let network_paused = reader.u8()?;
        Ok(Self {
            traction_control,
            anti_lock_brakes,
            fuel_mix,
            front_brake_bias,
            pit_limiter_status,
            fuel_in_tank,
            fuel_capacity,
            fuel_remaining_laps,
            max_rpm,
            idle_rpm,
            max_gears,
            drs_allowed,
            drs_activation_distance,
            actual_tyre_compound,
            visual_tyre_compound,
            tyres_age_laps,
            vehicle_fia_flags,
            engine_power_ice,
            engine_power_mguk,
            ers_store_energy,
            ers_deploy_mode,
            ers_harvested_this_lap_mguk,
            ers_harvested_this_lap_mguh,
            ers_harvest_limit_per_lap,
            ers_deployed_this_lap,
            network_paused,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarDamage {
    pub tyres_wear: [f32; 4],
    pub tyres_damage: [u8; 4],
    pub brakes_damage: [u8; 4],
    pub tyre_blisters: [u8; 4],
    pub front_left_wing_damage: u8,
    pub front_right_wing_damage: u8,
    pub rear_wing_damage: u8,
    pub floor_damage: u8,
    pub diffuser_damage: u8,
    pub sidepod_damage: u8,
    pub drs_fault: u8,
    pub ers_fault: u8,
    pub gear_box_damage: u8,
    pub engine_damage: u8,
    pub engine_mguh_wear: u8,
    pub engine_es_wear: u8,
    pub engine_ce_wear: u8,
    pub engine_ice_wear: u8,
    pub engine_mguk_wear: u8,
    pub engine_tc_wear: u8,
    pub engine_blown: u8,
    pub engine_seized: u8,
}

impl CarDamage {
    pub(crate) fn read(reader: &mut Reader<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            tyres_wear: reader.f32x4()?,
            tyres_damage: reader.u8x4()?,
            brakes_damage: reader.u8x4()?,
            tyre_blisters: reader.u8x4()?,
            front_left_wing_damage: reader.u8()?,
            front_right_wing_damage: reader.u8()?,
            rear_wing_damage: reader.u8()?,
            floor_damage: reader.u8()?,
            diffuser_damage: reader.u8()?,
            sidepod_damage: reader.u8()?,
            drs_fault: reader.u8()?,
            ers_fault: reader.u8()?,
            gear_box_damage: reader.u8()?,
            engine_damage: reader.u8()?,
            engine_mguh_wear: reader.u8()?,
            engine_es_wear: reader.u8()?,
            engine_ce_wear: reader.u8()?,
            engine_ice_wear: reader.u8()?,
            engine_mguk_wear: reader.u8()?,
            engine_tc_wear: reader.u8()?,
            engine_blown: reader.u8()?,
            engine_seized: reader.u8()?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionEx {
    pub suspension_position: [f32; 4],
    pub suspension_velocity: [f32; 4],
    pub suspension_acceleration: [f32; 4],
    pub wheel_speed: [f32; 4],
    pub wheel_slip_ratio: [f32; 4],
    pub wheel_slip_angle: [f32; 4],
    pub wheel_lat_force: [f32; 4],
    pub wheel_long_force: [f32; 4],
    pub height_of_cog_above_ground: f32,
    pub local_velocity: [f32; 3],
    pub angular_velocity: [f32; 3],
    pub angular_acceleration: [f32; 3],
    pub front_wheels_angle: f32,
    pub wheel_vert_force: [f32; 4],
    pub front_aero_height: f32,
    pub rear_aero_height: f32,
    pub front_roll_angle: f32,
    pub rear_roll_angle: f32,
    pub chassis_yaw: f32,
    pub chassis_pitch: f32,
    pub wheel_camber: [f32; 4],
    pub wheel_camber_gain: [f32; 4],
}

impl MotionEx {
    pub(crate) fn read(reader: &mut Reader<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            suspension_position: reader.f32x4()?,
            suspension_velocity: reader.f32x4()?,
            suspension_acceleration: reader.f32x4()?,
            wheel_speed: reader.f32x4()?,
            wheel_slip_ratio: reader.f32x4()?,
            wheel_slip_angle: reader.f32x4()?,
            wheel_lat_force: reader.f32x4()?,
            wheel_long_force: reader.f32x4()?,
            height_of_cog_above_ground: reader.f32()?,
            local_velocity: [reader.f32()?, reader.f32()?, reader.f32()?],
            angular_velocity: [reader.f32()?, reader.f32()?, reader.f32()?],
            angular_acceleration: [reader.f32()?, reader.f32()?, reader.f32()?],
            front_wheels_angle: reader.f32()?,
            wheel_vert_force: reader.f32x4()?,
            front_aero_height: reader.f32()?,
            rear_aero_height: reader.f32()?,
            front_roll_angle: reader.f32()?,
            rear_roll_angle: reader.f32()?,
            chassis_yaw: reader.f32()?,
            chassis_pitch: reader.f32()?,
            wheel_camber: reader.f32x4()?,
            wheel_camber_gain: reader.f32x4()?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Event {
    pub code: [u8; 4],
    pub details: EventDetails,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EventDetails {
    SessionStarted,
    SessionEnded,
    FastestLap {
        vehicle_idx: u8,
        lap_time: f32,
    },
    Retirement {
        vehicle_idx: u8,
        reason: u8,
    },
    DrsEnabled,
    DrsDisabled {
        reason: u8,
    },
    TeamMateInPits {
        vehicle_idx: u8,
    },
    ChequeredFlag,
    RaceWinner {
        vehicle_idx: u8,
    },
    Penalty {
        penalty_type: u8,
        infringement_type: u8,
        vehicle_idx: u8,
        other_vehicle_idx: u8,
        time: u8,
        lap_num: u8,
        places_gained: u8,
    },
    SpeedTrap {
        vehicle_idx: u8,
        speed: f32,
        is_overall_fastest_in_session: u8,
        is_driver_fastest_in_session: u8,
        fastest_vehicle_idx_in_session: u8,
        fastest_speed_in_session: f32,
    },
    StartLights {
        num_lights: u8,
    },
    LightsOut,
    DriveThroughServed {
        vehicle_idx: u8,
    },
    StopGoServed {
        vehicle_idx: u8,
        stop_time: f32,
    },
    Flashback {
        frame_identifier: u32,
        session_time: f32,
    },
    Buttons {
        button_status: u32,
    },
    RedFlag,
    Overtake {
        overtaking_vehicle_idx: u8,
        being_overtaken_vehicle_idx: u8,
    },
    SafetyCar {
        safety_car_type: u8,
        event_type: u8,
    },
    Collision {
        vehicle1_idx: u8,
        vehicle2_idx: u8,
        severity: Option<u8>,
    },
    Unknown,
}

impl Event {
    pub(crate) fn read(reader: &mut Reader<'_>, format: Format) -> Result<Self, DecodeError> {
        let code = reader.bytes::<4>()?;
        let r = reader;
        let details = match &code {
            b"SSTA" => EventDetails::SessionStarted,
            b"SEND" => EventDetails::SessionEnded,
            b"FTLP" => EventDetails::FastestLap {
                vehicle_idx: r.u8()?,
                lap_time: r.f32()?,
            },
            b"RTMT" => EventDetails::Retirement {
                vehicle_idx: r.u8()?,
                reason: r.u8()?,
            },
            b"DRSE" => EventDetails::DrsEnabled,
            b"DRSD" => EventDetails::DrsDisabled { reason: r.u8()? },
            b"TMPT" => EventDetails::TeamMateInPits {
                vehicle_idx: r.u8()?,
            },
            b"CHQF" => EventDetails::ChequeredFlag,
            b"RCWN" => EventDetails::RaceWinner {
                vehicle_idx: r.u8()?,
            },
            b"PENA" => EventDetails::Penalty {
                penalty_type: r.u8()?,
                infringement_type: r.u8()?,
                vehicle_idx: r.u8()?,
                other_vehicle_idx: r.u8()?,
                time: r.u8()?,
                lap_num: r.u8()?,
                places_gained: r.u8()?,
            },
            b"SPTP" => EventDetails::SpeedTrap {
                vehicle_idx: r.u8()?,
                speed: r.f32()?,
                is_overall_fastest_in_session: r.u8()?,
                is_driver_fastest_in_session: r.u8()?,
                fastest_vehicle_idx_in_session: r.u8()?,
                fastest_speed_in_session: r.f32()?,
            },
            b"STLG" => EventDetails::StartLights {
                num_lights: r.u8()?,
            },
            b"LGOT" => EventDetails::LightsOut,
            b"DTSV" => EventDetails::DriveThroughServed {
                vehicle_idx: r.u8()?,
            },
            b"SGSV" => EventDetails::StopGoServed {
                vehicle_idx: r.u8()?,
                stop_time: r.f32()?,
            },
            b"FLBK" => EventDetails::Flashback {
                frame_identifier: r.u32()?,
                session_time: r.f32()?,
            },
            b"BUTN" => EventDetails::Buttons {
                button_status: r.u32()?,
            },
            b"RDFL" => EventDetails::RedFlag,
            b"OVTK" => EventDetails::Overtake {
                overtaking_vehicle_idx: r.u8()?,
                being_overtaken_vehicle_idx: r.u8()?,
            },
            b"SCAR" => EventDetails::SafetyCar {
                safety_car_type: r.u8()?,
                event_type: r.u8()?,
            },
            b"COLL" => EventDetails::Collision {
                vehicle1_idx: r.u8()?,
                vehicle2_idx: r.u8()?,
                severity: match format {
                    Format::F1_25 => None,
                    Format::F1_26 => Some(r.u8()?),
                },
            },
            _ => EventDetails::Unknown,
        };
        Ok(Self { code, details })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CarTelemetry2 {
    pub active_aero_mode: u8,
    pub active_aero_available: u8,
    pub active_aero_activation_distance: u16,
    pub overtake_available: u8,
    pub overtake_active: u8,
    pub overtake_activation_distance: u16,
    pub regulations_2026: u8,
    pub driving_wrong_way: u8,
}

impl CarTelemetry2 {
    pub(crate) fn read(reader: &mut Reader<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            active_aero_mode: reader.u8()?,
            active_aero_available: reader.u8()?,
            active_aero_activation_distance: reader.u16()?,
            overtake_available: reader.u8()?,
            overtake_active: reader.u8()?,
            overtake_activation_distance: reader.u16()?,
            regulations_2026: reader.u8()?,
            driving_wrong_way: reader.u8()?,
        })
    }
}
