use super::packets::{
    CarDamage, CarStatus, CarTelemetry, CarTelemetry2, Event, EventDetails, LapData, Motion,
    MotionEx, Packet, Session,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub name: &'static str,
    pub value: f64,
}

macro_rules! wheels {
    ($prefix:literal) => {
        [
            concat!($prefix, ".rl"),
            concat!($prefix, ".rr"),
            concat!($prefix, ".fl"),
            concat!($prefix, ".fr"),
        ]
    };
}

const MS_PER_SECOND: f64 = 1000.0;
const SECONDS_PER_MINUTE: f64 = 60.0;

struct Sink<'a> {
    out: &'a mut Vec<Reading>,
}

impl Sink<'_> {
    fn push(&mut self, name: &'static str, value: impl Into<f64>) {
        let value = value.into();
        if value.is_finite() {
            self.out.push(Reading { name, value });
        }
    }

    fn push_ms_as_seconds(&mut self, name: &'static str, ms: impl Into<f64>) {
        self.push(name, ms.into() / MS_PER_SECOND);
    }

    fn push_split_time(&mut self, name: &'static str, minutes: u8, ms: u16) {
        self.push(
            name,
            f64::from(minutes) * SECONDS_PER_MINUTE + f64::from(ms) / MS_PER_SECOND,
        );
    }

    fn push_wheels<T: Copy + Into<f64>>(&mut self, names: [&'static str; 4], values: [T; 4]) {
        for (name, value) in names.into_iter().zip(values) {
            self.push(name, value);
        }
    }

    fn push_flag(&mut self, name: &'static str) {
        self.push(name, 1.0);
    }
}

pub fn readings(packet: &Packet, out: &mut Vec<Reading>) {
    let mut sink = Sink { out };
    match packet {
        Packet::Motion(motion) => motion_readings(motion, &mut sink),
        Packet::Session(session) => session_readings(session, &mut sink),
        Packet::LapData(lap) => lap_readings(lap, &mut sink),
        Packet::CarTelemetry(telemetry) => telemetry_readings(telemetry, &mut sink),
        Packet::CarStatus(status) => status_readings(status, &mut sink),
        Packet::CarDamage(damage) => damage_readings(damage, &mut sink),
        Packet::MotionEx(motion_ex) => motion_ex_readings(motion_ex, &mut sink),
        Packet::Event(event) => event_readings(event, &mut sink),
        Packet::CarTelemetry2(telemetry2) => telemetry2_readings(telemetry2, &mut sink),
        Packet::Other { .. } => {}
    }
}

fn motion_readings(m: &Motion, s: &mut Sink<'_>) {
    s.push("f1.motion.world_position_x", m.world_position[0]);
    s.push("f1.motion.world_position_y", m.world_position[1]);
    s.push("f1.motion.world_position_z", m.world_position[2]);
    s.push("f1.motion.world_velocity_x", m.world_velocity[0]);
    s.push("f1.motion.world_velocity_y", m.world_velocity[1]);
    s.push("f1.motion.world_velocity_z", m.world_velocity[2]);
    s.push("f1.motion.world_forward_dir_x", m.world_forward_dir[0]);
    s.push("f1.motion.world_forward_dir_y", m.world_forward_dir[1]);
    s.push("f1.motion.world_forward_dir_z", m.world_forward_dir[2]);
    s.push("f1.motion.world_right_dir_x", m.world_right_dir[0]);
    s.push("f1.motion.world_right_dir_y", m.world_right_dir[1]);
    s.push("f1.motion.world_right_dir_z", m.world_right_dir[2]);
    s.push("f1.motion.g_force_lateral", m.g_force_lateral);
    s.push("f1.motion.g_force_longitudinal", m.g_force_longitudinal);
    s.push("f1.motion.g_force_vertical", m.g_force_vertical);
    s.push("f1.motion.yaw", m.yaw);
    s.push("f1.motion.pitch", m.pitch);
    s.push("f1.motion.roll", m.roll);
}

fn session_readings(x: &Session, s: &mut Sink<'_>) {
    s.push("f1.session.weather", x.weather);
    s.push("f1.session.track_temperature", x.track_temperature);
    s.push("f1.session.air_temperature", x.air_temperature);
    s.push("f1.session.total_laps", x.total_laps);
    s.push("f1.session.track_length", x.track_length);
    s.push("f1.session.session_type", x.session_type);
    s.push("f1.session.track_id", x.track_id);
    s.push("f1.session.formula", x.formula);
    s.push("f1.session.time_left", x.session_time_left);
    s.push("f1.session.duration", x.session_duration);
    s.push("f1.session.pit_speed_limit", x.pit_speed_limit);
    s.push("f1.session.game_paused", x.game_paused);
    s.push("f1.session.is_spectating", x.is_spectating);
    s.push("f1.session.spectator_car_index", x.spectator_car_index);
    s.push("f1.session.safety_car_status", x.safety_car_status);
    s.push("f1.session.network_game", x.network_game);
    s.push("f1.session.forecast_accuracy", x.forecast_accuracy);
    s.push("f1.session.ai_difficulty", x.ai_difficulty);
    s.push(
        "f1.session.pit_stop_window_ideal_lap",
        x.pit_stop_window_ideal_lap,
    );
    s.push(
        "f1.session.pit_stop_window_latest_lap",
        x.pit_stop_window_latest_lap,
    );
    s.push(
        "f1.session.pit_stop_rejoin_position",
        x.pit_stop_rejoin_position,
    );
    s.push("f1.session.game_mode", x.game_mode);
    s.push("f1.session.rule_set", x.rule_set);
    s.push("f1.session.time_of_day", x.time_of_day);
    s.push("f1.session.session_length", x.session_length);
    s.push(
        "f1.session.num_safety_car_periods",
        x.num_safety_car_periods,
    );
    s.push(
        "f1.session.num_virtual_safety_car_periods",
        x.num_virtual_safety_car_periods,
    );
    s.push("f1.session.num_red_flag_periods", x.num_red_flag_periods);
    s.push(
        "f1.session.sector2_lap_distance_start",
        x.sector2_lap_distance_start,
    );
    s.push(
        "f1.session.sector3_lap_distance_start",
        x.sector3_lap_distance_start,
    );
    if let Some(pack) = &x.season_pack {
        s.push(
            "f1.session.active_aero_track_status",
            pack.active_aero_track_status,
        );
        s.push(
            "f1.session.num_active_aero_zones_full",
            pack.num_active_aero_zones_full,
        );
        s.push(
            "f1.session.num_active_aero_zones_partial",
            pack.num_active_aero_zones_partial,
        );
        s.push("f1.session.num_drs_zones", pack.num_drs_zones);
        s.push("f1.session.start_reaction_time", pack.start_reaction_time);
    }
}

fn lap_readings(l: &LapData, s: &mut Sink<'_>) {
    s.push_ms_as_seconds("f1.lap.last_lap_time", l.last_lap_time_ms);
    s.push_ms_as_seconds("f1.lap.current_lap_time", l.current_lap_time_ms);
    s.push_split_time(
        "f1.lap.sector1_time",
        l.sector1_time_minutes_part,
        l.sector1_time_ms_part,
    );
    s.push_split_time(
        "f1.lap.sector2_time",
        l.sector2_time_minutes_part,
        l.sector2_time_ms_part,
    );
    s.push_split_time(
        "f1.lap.delta_to_car_in_front",
        l.delta_to_car_in_front_minutes_part,
        l.delta_to_car_in_front_ms_part,
    );
    s.push_split_time(
        "f1.lap.delta_to_race_leader",
        l.delta_to_race_leader_minutes_part,
        l.delta_to_race_leader_ms_part,
    );
    s.push("f1.lap.lap_distance", l.lap_distance);
    s.push("f1.lap.total_distance", l.total_distance);
    s.push("f1.lap.safety_car_delta", l.safety_car_delta);
    s.push("f1.lap.position", l.car_position);
    s.push("f1.lap.current_lap_num", l.current_lap_num);
    s.push("f1.lap.pit_status", l.pit_status);
    s.push("f1.lap.num_pit_stops", l.num_pit_stops);
    s.push("f1.lap.sector", l.sector);
    s.push("f1.lap.current_lap_invalid", l.current_lap_invalid);
    s.push("f1.lap.penalties", l.penalties);
    s.push("f1.lap.total_warnings", l.total_warnings);
    s.push("f1.lap.corner_cutting_warnings", l.corner_cutting_warnings);
    s.push(
        "f1.lap.num_unserved_drive_through_pens",
        l.num_unserved_drive_through_pens,
    );
    s.push(
        "f1.lap.num_unserved_stop_go_pens",
        l.num_unserved_stop_go_pens,
    );
    s.push("f1.lap.grid_position", l.grid_position);
    s.push("f1.lap.driver_status", l.driver_status);
    s.push("f1.lap.result_status", l.result_status);
    s.push("f1.lap.pit_lane_timer_active", l.pit_lane_timer_active);
    s.push_ms_as_seconds("f1.lap.pit_lane_time_in_lane", l.pit_lane_time_in_lane_ms);
    s.push_ms_as_seconds("f1.lap.pit_stop_timer", l.pit_stop_timer_ms);
    s.push(
        "f1.lap.pit_stop_should_serve_pen",
        l.pit_stop_should_serve_pen,
    );
    s.push(
        "f1.lap.speed_trap_fastest_speed",
        l.speed_trap_fastest_speed,
    );
    s.push("f1.lap.speed_trap_fastest_lap", l.speed_trap_fastest_lap);
}

fn telemetry_readings(t: &CarTelemetry, s: &mut Sink<'_>) {
    s.push("f1.telemetry.speed", t.speed);
    s.push("f1.telemetry.throttle", t.throttle);
    s.push("f1.telemetry.steer", t.steer);
    s.push("f1.telemetry.brake", t.brake);
    s.push("f1.telemetry.clutch", t.clutch);
    s.push("f1.telemetry.gear", t.gear);
    s.push("f1.telemetry.engine_rpm", t.engine_rpm);
    s.push("f1.telemetry.drs", t.drs);
    s.push("f1.telemetry.rev_lights_percent", t.rev_lights_percent);
    s.push("f1.telemetry.rev_lights_bit_value", t.rev_lights_bit_value);
    s.push_wheels(
        wheels!("f1.telemetry.brake_temperature"),
        t.brakes_temperature,
    );
    s.push_wheels(
        wheels!("f1.telemetry.tyre_surface_temperature"),
        t.tyres_surface_temperature,
    );
    s.push_wheels(
        wheels!("f1.telemetry.tyre_inner_temperature"),
        t.tyres_inner_temperature,
    );
    s.push("f1.telemetry.engine_temperature", t.engine_temperature);
    s.push_wheels(wheels!("f1.telemetry.tyre_pressure"), t.tyres_pressure);
    s.push_wheels(wheels!("f1.telemetry.surface_type"), t.surface_type);
    s.push("f1.telemetry.mfd_panel_index", t.mfd_panel_index);
    s.push("f1.telemetry.suggested_gear", t.suggested_gear);
}

fn status_readings(c: &CarStatus, s: &mut Sink<'_>) {
    s.push("f1.status.traction_control", c.traction_control);
    s.push("f1.status.anti_lock_brakes", c.anti_lock_brakes);
    s.push("f1.status.fuel_mix", c.fuel_mix);
    s.push("f1.status.front_brake_bias", c.front_brake_bias);
    s.push("f1.status.pit_limiter_status", c.pit_limiter_status);
    s.push("f1.status.fuel_in_tank", c.fuel_in_tank);
    s.push("f1.status.fuel_capacity", c.fuel_capacity);
    s.push("f1.status.fuel_remaining_laps", c.fuel_remaining_laps);
    s.push("f1.status.max_rpm", c.max_rpm);
    s.push("f1.status.idle_rpm", c.idle_rpm);
    s.push("f1.status.max_gears", c.max_gears);
    s.push("f1.status.drs_allowed", c.drs_allowed);
    s.push(
        "f1.status.drs_activation_distance",
        c.drs_activation_distance,
    );
    s.push("f1.status.tyre_compound_actual", c.actual_tyre_compound);
    s.push("f1.status.tyre_compound_visual", c.visual_tyre_compound);
    s.push("f1.status.tyre_age_laps", c.tyres_age_laps);
    s.push("f1.status.vehicle_fia_flags", c.vehicle_fia_flags);
    s.push("f1.status.engine_power_ice", c.engine_power_ice);
    s.push("f1.status.engine_power_mguk", c.engine_power_mguk);
    s.push("f1.status.ers_store_energy", c.ers_store_energy);
    s.push("f1.status.ers_deploy_mode", c.ers_deploy_mode);
    s.push(
        "f1.status.ers_harvested_this_lap_mguk",
        c.ers_harvested_this_lap_mguk,
    );
    s.push(
        "f1.status.ers_harvested_this_lap_mguh",
        c.ers_harvested_this_lap_mguh,
    );
    if let Some(limit) = c.ers_harvest_limit_per_lap {
        s.push("f1.status.ers_harvest_limit_per_lap", limit);
    }
    s.push("f1.status.ers_deployed_this_lap", c.ers_deployed_this_lap);
    s.push("f1.status.network_paused", c.network_paused);
}

fn damage_readings(d: &CarDamage, s: &mut Sink<'_>) {
    s.push_wheels(wheels!("f1.damage.tyre_wear"), d.tyres_wear);
    s.push_wheels(wheels!("f1.damage.tyre_damage"), d.tyres_damage);
    s.push_wheels(wheels!("f1.damage.brake_damage"), d.brakes_damage);
    s.push_wheels(wheels!("f1.damage.tyre_blisters"), d.tyre_blisters);
    s.push("f1.damage.front_left_wing", d.front_left_wing_damage);
    s.push("f1.damage.front_right_wing", d.front_right_wing_damage);
    s.push("f1.damage.rear_wing", d.rear_wing_damage);
    s.push("f1.damage.floor", d.floor_damage);
    s.push("f1.damage.diffuser", d.diffuser_damage);
    s.push("f1.damage.sidepod", d.sidepod_damage);
    s.push("f1.damage.drs_fault", d.drs_fault);
    s.push("f1.damage.ers_fault", d.ers_fault);
    s.push("f1.damage.gearbox", d.gear_box_damage);
    s.push("f1.damage.engine", d.engine_damage);
    s.push("f1.damage.engine_mguh_wear", d.engine_mguh_wear);
    s.push("f1.damage.engine_es_wear", d.engine_es_wear);
    s.push("f1.damage.engine_ce_wear", d.engine_ce_wear);
    s.push("f1.damage.engine_ice_wear", d.engine_ice_wear);
    s.push("f1.damage.engine_mguk_wear", d.engine_mguk_wear);
    s.push("f1.damage.engine_tc_wear", d.engine_tc_wear);
    s.push("f1.damage.engine_blown", d.engine_blown);
    s.push("f1.damage.engine_seized", d.engine_seized);
}

fn motion_ex_readings(m: &MotionEx, s: &mut Sink<'_>) {
    s.push_wheels(
        wheels!("f1.motion_ex.suspension_position"),
        m.suspension_position,
    );
    s.push_wheels(
        wheels!("f1.motion_ex.suspension_velocity"),
        m.suspension_velocity,
    );
    s.push_wheels(
        wheels!("f1.motion_ex.suspension_acceleration"),
        m.suspension_acceleration,
    );
    s.push_wheels(wheels!("f1.motion_ex.wheel_speed"), m.wheel_speed);
    s.push_wheels(wheels!("f1.motion_ex.wheel_slip_ratio"), m.wheel_slip_ratio);
    s.push_wheels(wheels!("f1.motion_ex.wheel_slip_angle"), m.wheel_slip_angle);
    s.push_wheels(wheels!("f1.motion_ex.wheel_lat_force"), m.wheel_lat_force);
    s.push_wheels(wheels!("f1.motion_ex.wheel_long_force"), m.wheel_long_force);
    s.push_wheels(wheels!("f1.motion_ex.wheel_vert_force"), m.wheel_vert_force);
    s.push_wheels(wheels!("f1.motion_ex.wheel_camber"), m.wheel_camber);
    s.push_wheels(
        wheels!("f1.motion_ex.wheel_camber_gain"),
        m.wheel_camber_gain,
    );
    s.push(
        "f1.motion_ex.height_of_cog_above_ground",
        m.height_of_cog_above_ground,
    );
    s.push("f1.motion_ex.local_velocity_x", m.local_velocity[0]);
    s.push("f1.motion_ex.local_velocity_y", m.local_velocity[1]);
    s.push("f1.motion_ex.local_velocity_z", m.local_velocity[2]);
    s.push("f1.motion_ex.angular_velocity_x", m.angular_velocity[0]);
    s.push("f1.motion_ex.angular_velocity_y", m.angular_velocity[1]);
    s.push("f1.motion_ex.angular_velocity_z", m.angular_velocity[2]);
    s.push(
        "f1.motion_ex.angular_acceleration_x",
        m.angular_acceleration[0],
    );
    s.push(
        "f1.motion_ex.angular_acceleration_y",
        m.angular_acceleration[1],
    );
    s.push(
        "f1.motion_ex.angular_acceleration_z",
        m.angular_acceleration[2],
    );
    s.push("f1.motion_ex.front_wheels_angle", m.front_wheels_angle);
    s.push("f1.motion_ex.front_aero_height", m.front_aero_height);
    s.push("f1.motion_ex.rear_aero_height", m.rear_aero_height);
    s.push("f1.motion_ex.front_roll_angle", m.front_roll_angle);
    s.push("f1.motion_ex.rear_roll_angle", m.rear_roll_angle);
    s.push("f1.motion_ex.chassis_yaw", m.chassis_yaw);
    s.push("f1.motion_ex.chassis_pitch", m.chassis_pitch);
}

fn event_readings(e: &Event, s: &mut Sink<'_>) {
    match e.details {
        EventDetails::SessionStarted => s.push_flag("f1.event.session_started"),
        EventDetails::SessionEnded => s.push_flag("f1.event.session_ended"),
        EventDetails::DrsEnabled => s.push_flag("f1.event.drs_enabled"),
        EventDetails::DrsDisabled { reason } => s.push("f1.event.drs_disabled_reason", reason),
        EventDetails::ChequeredFlag => s.push_flag("f1.event.chequered_flag"),
        EventDetails::StartLights { num_lights } => s.push("f1.event.start_lights", num_lights),
        EventDetails::LightsOut => s.push_flag("f1.event.lights_out"),
        EventDetails::RedFlag => s.push_flag("f1.event.red_flag"),
        EventDetails::Buttons { button_status } => s.push("f1.event.button_status", button_status),
        EventDetails::SafetyCar {
            safety_car_type,
            event_type,
        } => {
            s.push("f1.event.safety_car_type", safety_car_type);
            s.push("f1.event.safety_car_event_type", event_type);
        }
        EventDetails::Flashback {
            frame_identifier,
            session_time,
        } => {
            s.push("f1.event.flashback_frame_identifier", frame_identifier);
            s.push("f1.event.flashback_session_time", session_time);
        }
        _ => {}
    }
}

fn telemetry2_readings(t: &CarTelemetry2, s: &mut Sink<'_>) {
    s.push("f1.telemetry2.active_aero_mode", t.active_aero_mode);
    s.push(
        "f1.telemetry2.active_aero_available",
        t.active_aero_available,
    );
    s.push(
        "f1.telemetry2.active_aero_activation_distance",
        t.active_aero_activation_distance,
    );
    s.push("f1.telemetry2.overtake_available", t.overtake_available);
    s.push("f1.telemetry2.overtake_active", t.overtake_active);
    s.push(
        "f1.telemetry2.overtake_activation_distance",
        t.overtake_activation_distance,
    );
    s.push("f1.telemetry2.regulations_2026", t.regulations_2026);
    s.push("f1.telemetry2.driving_wrong_way", t.driving_wrong_way);
}
