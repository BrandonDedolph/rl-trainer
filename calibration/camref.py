#!/usr/bin/env python3
"""Reference model of Rocket League's player camera, replayed against recordings.

The model follows the game's own camera script (CameraState_Car_TA,
CameraState_BallCam_TA, CameraStateBlender_X, Camera_X, Camera_TA), recovered
with calibration/ue3decomp.py from the running game, and the archetype
constants read with rlcal_reflect. It exists to validate that algorithm
against RLCal recordings before it is ported to src/render/camera.rs, and to
measure how close the port must be.

    calibration/camref.py [recordings-dir] [test ...]

Per test it prints the camera position error (uu), view direction error and
roll error (degrees) and FOV error over the scripted part of the recording.
Rotators are Unreal units (65536 per turn) held as ints, truncated the way the
engine truncates them, because the camera accumulates them frame by frame.
"""
import csv
import math
import os
import sys

import numpy as np

# --- archetype constants (Archetypes.Camera.CameraState_Car / Camera_Default)
INTERP_TO_AIR_RATE = 4.0
INTERP_TO_GROUND_RATE = 2.0
FOCUS_RATE, FOCUS_MAX_DIST = 6.32, 100.0
FOCUS_OFFSET_RATE = 2.03
DISTANCE_RATE = 4.14
GROUND_ROT_RATE = 13.39
GROUND_ROT_RATE_WALL = 2.03
STIFFNESS_RATE_SCALE_MAX = 3.427
AIR_VEL_INFLUENCE, AIR_VEL_INFLUENCE_MAX_SPEED = 35.0, 10.0
DISTANCE_SPEED_SCALE, DISTANCE_OFFSET_MIN = 0.05, -50.0
MAX_SPEED_FOV, FOV_INTERP_SPEED = 5.0, 25.0
SUPERSONIC_FOV, SUPERSONIC_FOV_INTERP_SPEED = 10.0, 40.0
ROLL_SCALE = 0.1
BOUNCY_CHASSIS_SCALE = 0.065
GROUND_NORMAL_RATE = 10.46
BALLCAM_ROT_RATE = 8.59
BALLCAM_PITCH_SCALE = 0.8
BALLCAM_PITCH_FOCUS_Z = 0.005
BALLCAM_PITCH_EXTENT = (4000.0, 8000.0)
CAR_MAX_SPEED = 2300.0
GROUND_CLAMP_Z = 10.0  # Camera_TA.GroundClampZOffset above the pylon's GroundZ (0)
DEG = 65536.0 / 360.0


# --- Unreal math -----------------------------------------------------------
def trunc(x):
    return int(math.trunc(x))


def norm_axis(a):
    a &= 0xFFFF
    return a - 65536 if a > 32767 else a


def rnorm(r):
    return (norm_axis(r[0]), norm_axis(r[1]), norm_axis(r[2]))


def radd(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def rsub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def rscale(a, s):
    return (trunc(a[0] * s), trunc(a[1] * s), trunc(a[2] * s))


def rlerp(a, b, alpha):  # Object.RLerp with bShortestPath
    return radd(a, rscale(rnorm(rsub(b, a)), alpha))


def smooth_alpha(rate, dt):  # Object.GetSmoothInterpLerpValue
    return 1.0 - math.exp(-rate * dt)


def axes(r):
    """FRotationMatrix axes (forward, right, up) of a rotator."""
    p, y, ro = (v * math.pi / 32768.0 for v in r)
    sp, cp, sy, cy, sr, cr = math.sin(p), math.cos(p), math.sin(y), math.cos(y), math.sin(ro), math.cos(ro)
    f = np.array([cp * cy, cp * sy, sp])
    rt = np.array([sr * sp * cy - cr * sy, sr * sp * sy + cr * cy, -sr * cp])
    up = np.array([-(cr * sp * cy + sr * sy), cy * sr - cr * sp * sy, cr * cp])
    return f, rt, up


def rvec(r):
    return axes(r)[0]


def vrot(v):  # FVector::Rotation
    yaw = trunc(math.atan2(v[1], v[0]) * 32768.0 / math.pi)
    pitch = trunc(math.atan2(v[2], math.hypot(v[0], v[1])) * 32768.0 / math.pi)
    return (pitch, yaw, 0)


def normal(v):
    n = np.linalg.norm(v)
    return v / n if n > 1e-8 else np.zeros(3)


def lerp(a, b, t):
    return a + (b - a) * t


class InterpVector:  # CameraState_Car_TA.UpdateInterpVector (frame-rate independent path)
    def __init__(self, rate, max_distance=0.0):
        self.rate, self.max_distance = rate, max_distance
        self.loc = None

    def update(self, target, dt):
        if self.loc is None:
            self.loc = target.copy()
            return
        self.loc = lerp(self.loc, target, smooth_alpha(self.rate, dt))
        delta = target - self.loc
        if self.max_distance > 0 and delta @ delta > self.max_distance ** 2:
            self.loc = target - normal(delta) * self.max_distance


class Settings:
    def __init__(self, fov=110.0, height=100.0, pitch=-5.0, distance=270.0, stiffness=0.4,
                 swivel_speed=6.5, transition_speed=1.8):
        self.fov, self.height, self.pitch, self.distance = fov, height, pitch, distance
        self.stiffness, self.swivel_speed, self.transition_speed = stiffness, swivel_speed, transition_speed


class POV:  # Camera_X.CameraOrientation
    def __init__(self):
        self.focus = np.zeros(3)
        self.rot = (0, 0, 0)
        self.distance = 0.0
        self.fov = 90.0
        self.loc = np.zeros(3)

    def copy(self):
        p = POV()
        p.focus, p.rot, p.distance, p.fov, p.loc = self.focus.copy(), self.rot, self.distance, self.fov, self.loc.copy()
        return p

    def finalize(self):  # Camera_X.FinalizeOrientation
        self.rot = rnorm(self.rot)
        self.loc = self.focus - rvec(self.rot) * self.distance


class CarSample:
    """What the camera reads from the car each frame.

    on_ground is CameraState_CarRef_TA.IsOnGround: the car is on the ground and
    its jump component is not active. ground_normal is Vehicle_TA.GetGroundNormal.
    chassis is the ChassisSpringControl bone rotation (visual suspension)."""
    def __init__(self, loc, rot, vel, on_ground, ground_normal, supersonic, chassis=(0, 0, 0)):
        self.loc, self.rot, self.vel = loc, rot, vel
        self.on_ground, self.ground_normal, self.supersonic = on_ground, ground_normal, supersonic
        self.chassis = chassis


class CarCamera:
    """CameraState_Car_TA, with the CameraState_BallCam_TA overrides when ballcam is set."""

    def __init__(self, s: Settings, ballcam=False):
        self.s, self.ballcam = s, ballcam
        self.focus_interp = InterpVector(FOCUS_RATE, FOCUS_MAX_DIST)
        self.focus_offset_interp = InterpVector(FOCUS_OFFSET_RATE)
        self.distance_interp = InterpVector(DISTANCE_RATE)
        self.first = True
        self.on_ground = False
        self.air_ground_blend = 0.0
        self.ground_normal = np.array([0.0, 0.0, 1.0])
        self.rot_ground = (0, 0, 0)
        self.rot_wall = (0, 0, 0)
        self.ball_loc = np.zeros(3)

    # BeginCameraState
    def begin(self, car: CarSample):
        self.update_view_offset()
        self.on_ground = car.on_ground
        self.air_ground_blend = 1.0 if self.on_ground else 0.0
        self.ground_normal = car.ground_normal.copy()
        self.first = True
        self.focus_interp.loc = self.distance_interp.loc = self.focus_offset_interp.loc = None

    def update_view_offset(self):
        self.vo_focus_z = self.s.height
        self.vo_pitch = trunc(self.s.pitch * 182.04440307617188)
        self.vo_distance = self.s.distance  # CameraStartDistance 0, car scale 1

    def update_air_ground_blend(self, car, dt):
        if self.on_ground != car.on_ground:
            self.on_ground = car.on_ground
            if self.on_ground:
                self.ground_normal = car.ground_normal.copy()
        if self.on_ground:
            self.air_ground_blend += INTERP_TO_GROUND_RATE * dt
        else:
            self.air_ground_blend -= INTERP_TO_AIR_RATE * dt
        self.air_ground_blend = min(max(self.air_ground_blend, 0.0), 1.0)

    def update_focus_world_offset(self, car, dt):
        if self.ballcam:
            self.focus_offset_interp.loc = np.array([0.0, 0.0, self.vo_focus_z])
            return
        if self.air_ground_blend >= 1.0:
            target = axes(car.rot)[2] * self.vo_focus_z
        else:
            target = np.array([0.0, 0.0, self.vo_focus_z])
        self.focus_offset_interp.update(target, dt)

    def update_focus(self, car, pov, dt):
        self.focus_interp.max_distance = 0.001 if self.ballcam else FOCUS_MAX_DIST
        focus = car.loc + self.focus_offset_interp.loc
        self.focus_interp.update(focus, dt)
        fwd = rvec(pov.rot)
        off = self.focus_interp.loc - pov.loc
        off = off - fwd * (fwd @ off)
        off = off + fwd * (fwd @ (focus - pov.loc))
        pov.focus = lerp(pov.loc + off, focus, self.s.stiffness)

    def add_pitch_offset(self, r):
        return (r[0] + min(self.vo_pitch, 16384 - r[0]), r[1], r[2])

    def update_ground_pov(self, car, pov, dt):
        self.ground_normal = normal(lerp(self.ground_normal, car.ground_normal, smooth_alpha(GROUND_NORMAL_RATE, dt)))
        u = self.ground_normal
        r = np.cross(u, rvec(car.rot))
        f = np.cross(r, u)
        car_pitch = float(vrot(f)[0])
        blend = min(abs(car_pitch) / 48000.0, 1.0)
        cam_dir = lerp(f, -u if car_pitch > 0 else u, blend)
        new_rot = self.add_pitch_offset(vrot(cam_dir))
        if self.first:
            pov.rot = new_rot
            return
        scale = lerp(1.0, STIFFNESS_RATE_SCALE_MAX, self.s.stiffness)
        if self.s.stiffness < 1.0:
            self.rot_ground = rlerp(pov.rot, new_rot, smooth_alpha(GROUND_ROT_RATE * scale, dt))
        else:
            self.rot_ground = new_rot
        self.rot_wall = rlerp(pov.rot, new_rot, smooth_alpha(GROUND_ROT_RATE_WALL * scale, dt))
        pov.rot = rlerp(self.rot_ground, self.rot_wall, 1.0 - abs(u[2]))

    def update_air_pov(self, car, pov, dt):
        if self.first:
            speed2d = math.hypot(car.vel[0], car.vel[1])
            yaw = rlerp(car.rot, vrot(car.vel), min(speed2d / 500.0, 1.0))[1]
            pov.rot = self.add_pitch_offset((0, yaw, 0))
            return
        speed = np.linalg.norm(car.vel)
        rate = lerp(AIR_VEL_INFLUENCE, AIR_VEL_INFLUENCE_MAX_SPEED, min(speed / CAR_MAX_SPEED, 1.0))
        new_rot = vrot(pov.focus - pov.loc)
        new_rot = rlerp(pov.rot, new_rot, min(rate * (1.0 / 60.0), 1.0))
        speed2d = math.hypot(car.vel[0], car.vel[1]) / CAR_MAX_SPEED
        if car.vel @ rvec(new_rot) < 0.0:  # ScalePitch
            new_rot = (trunc(new_rot[0] * (1.0 - speed2d)), new_rot[1], new_rot[2])
        pov.rot = new_rot

    def update_air_and_ground(self, car, pov, dt):
        if self.ballcam:
            return self.update_ballcam_rotation(car, pov, dt)
        if self.air_ground_blend >= 1.0:
            self.update_ground_pov(car, pov, dt)
        elif self.air_ground_blend <= 0.0:
            self.update_air_pov(car, pov, dt)
        else:
            air, ground = pov.copy(), pov.copy()
            self.update_ground_pov(car, ground, dt)
            self.update_air_pov(car, air, dt)
            a = self.air_ground_blend  # Camera_X.BlendCameraOrientations(Air, Ground, Blend)
            pov.distance = lerp(air.distance, ground.distance, a)
            pov.focus = lerp(air.focus, ground.focus, a)
            pov.rot = rlerp(air.rot, ground.rot, a)
            pov.fov = lerp(air.fov, ground.fov, a)
            pov.finalize()

    def update_ballcam_rotation(self, car, pov, dt):
        ball = self.ball_loc
        to_ball = vrot(ball - pov.focus)
        pov.focus = pov.focus + np.array([0.0, 0.0, abs(float(to_ball[0])) * BALLCAM_PITCH_FOCUS_Z])
        to_ball = vrot(ball - pov.focus)
        lo, hi = BALLCAM_PITCH_EXTENT
        strength = min(max((abs(float(to_ball[0])) - lo) / (hi - lo), 0.0), 1.0)
        pitch = trunc(lerp(float(self.vo_pitch), float(to_ball[0]), BALLCAM_PITCH_SCALE * strength))
        target = (pitch, to_ball[1], to_ball[2])
        pov.rot = target if self.first else rlerp(pov.rot, target, smooth_alpha(BALLCAM_ROT_RATE, dt))

    def update_distance(self, car, pov, dt):
        vel_dir = rvec(pov.rot)
        d = self.vo_distance + max((car.vel @ vel_dir) * DISTANCE_SPEED_SCALE * (1.0 - self.s.stiffness),
                                   DISTANCE_OFFSET_MIN)
        self.distance_interp.update(np.array([d, 0.0, 0.0]), dt)
        pov.distance = float(self.distance_interp.loc[0])

    def update_fov(self, car, pov, dt):
        if car.supersonic:
            new_fov, speed = self.s.fov + SUPERSONIC_FOV, SUPERSONIC_FOV_INTERP_SPEED
        else:
            new_fov = lerp(self.s.fov, self.s.fov + MAX_SPEED_FOV, np.linalg.norm(car.vel) / CAR_MAX_SPEED)
            speed = FOV_INTERP_SPEED
        if self.first:
            pov.fov = new_fov
        else:
            m = speed * dt
            pov.fov += min(max(new_fov - pov.fov, -m), m)

    def update_rotation_modifiers(self, car, pov, dt):
        if self.ballcam or self.air_ground_blend <= 0.0:
            return
        right = axes(car.rot)[1]
        roll = trunc(float(vrot(right)[0]) * -ROLL_SCALE * self.air_ground_blend)
        pov.rot = (pov.rot[0], pov.rot[1], roll)
        if dt > 0:
            pov.rot = radd(pov.rot, rscale(rscale(car.chassis, BOUNCY_CHASSIS_SCALE), 60.0 / (1.0 / dt)))

    # UpdateValidPOV
    def update(self, car: CarSample, pov: POV, dt):
        self.update_view_offset()
        self.update_air_ground_blend(car, dt)
        self.update_focus_world_offset(car, dt)
        self.update_focus(car, pov, dt)
        self.update_air_and_ground(car, pov, dt)
        self.update_distance(car, pov, dt)
        self.update_fov(car, pov, dt)
        self.update_rotation_modifiers(car, pov, dt)
        self.first = False


def blend_time(s: Settings):  # CameraState_Car_TA.StaticOverrideBlendParams
    t = min(max(s.transition_speed, 1.0), 2.0)
    return lerp(0.5, 0.0, min(max(t - 1.0, 0.0), 1.0))


class Camera:
    """Camera_X.UpdateCamera with a CameraStateBlender_X between car and ball cam."""

    def __init__(self, s: Settings, aspect=None):
        self.s, self.aspect = s, aspect
        self.pre = POV()
        self.state = None
        self.trans_rem = 0.0
        self.trans_time = 0.0
        self.delta = None  # (focus, rot, distance, fov) at the start of the transition

    def set_state(self, ballcam, car):
        if self.state is not None and self.state.ballcam == ballcam:
            return
        old = self.state
        self.state = CarCamera(self.s, ballcam)
        if old is None:
            self.state.begin(car)
            return
        snap = self.pre.copy()
        new_state, self._pending_old = self.state, old
        t = blend_time(self.s)
        if t > 0:
            self.trans_time = self.trans_rem = t
            self.snapshot = snap
            self.started = False
        else:
            new_state.begin(car)

    def update(self, car: CarSample, ball, dt):
        st = self.state
        st.ball_loc = ball
        if self.trans_rem > 0:
            self.trans_rem -= dt
            if self.trans_rem <= 0 and not self.started:
                st.begin(car)
                self.started = True
        if self.trans_rem > 0:
            if not self.started:
                self.started = True
                snap = self.snapshot
                rot_last = snap.rot
                old = self._pending_old
                old.ball_loc = ball
                old.update(car, snap, dt)
                snap.rot = rot_last
                st.begin(car)
                st.update(car, self.pre, dt)
                self.delta = (snap.focus - self.pre.focus, rnorm(rsub(snap.rot, self.pre.rot)),
                              snap.distance - self.pre.distance, snap.fov - self.pre.fov)
            else:
                st.update(car, self.pre, dt)
        else:
            st.update(car, self.pre, dt)
        self.pre.finalize()
        post = self.pre.copy()
        if self.trans_rem > 0 and self.delta is not None:
            pct = (self.trans_rem / self.trans_time) ** 2  # BlendFunction 2 (ease in), BlendExp 2
            f, r, d, fov = self.delta
            post.focus = post.focus + f * pct
            post.rot = radd(post.rot, rscale(r, pct))
            post.distance += d * pct
            post.fov += fov * pct
            post.finalize()
        if self.aspect is not None:  # CameraUtils_X.UpdateAspectRatioFOV
            post.fov = 2.0 * math.degrees(math.atan(self.aspect * 0.5625 * math.tan(math.radians(post.fov) * 0.5)))
        post.loc = post.loc.copy()
        post.loc[2] = max(post.loc[2], GROUND_CLAMP_Z)  # Camera_TA.ClipToField
        return post


# --- recordings ------------------------------------------------------------
def load(path):
    lines = open(path).read().splitlines()
    meta = {}
    for l in lines:
        if l.startswith("#"):
            for tok in l[1:].split():
                if "=" in tok:
                    k, v = tok.split("=", 1)
                    meta[k] = v
    rows = list(csv.DictReader(l for l in lines if not l.startswith("#")))
    return meta, rows


def settings_from(meta):
    return Settings(*(float(meta[k]) for k in ("fov", "height", "pitch", "distance", "stiffness",
                                                "swivel_speed", "transition_speed")))


def replay(path, lag=0):
    meta, rows = load(path)
    s = settings_from(meta)
    f = lambda r, k: float(r[k])
    w, h = (float(v) for v in meta.get("screen", "16x9").split("x"))
    cam = Camera(s, w / h)
    full = "gn_x" in rows[0]
    supersonic = False
    out = []
    prev_t = None
    for i, r in enumerate(rows):
        src = rows[min(max(i - lag, 0), len(rows) - 1)]
        rot = (int(f(src, "car_pitch")), int(f(src, "car_yaw")), int(f(src, "car_roll")))
        vel = np.array([f(src, "car_vx"), f(src, "car_vy"), f(src, "car_vz")])
        speed = np.linalg.norm(vel)
        loc = np.array([f(src, "car_x"), f(src, "car_y"), f(src, "car_z")])
        on_ground = f(src, "on_ground") > 0
        if full:  # recorded with the camera's own inputs
            supersonic = f(src, "supersonic") > 0
            on_ground = on_ground and f(src, "jump_active") == 0
            gn = np.array([f(src, "gn_x"), f(src, "gn_y"), f(src, "gn_z")])
            chassis = tuple(int(f(src, k)) for k in ("chassis_pitch", "chassis_yaw", "chassis_roll"))
        else:
            supersonic = speed >= 2200.0 or (supersonic and speed >= 2100.0)
            gn, chassis = axes(rot)[2], (0, 0, 0)
        car = CarSample(loc, rot, vel, on_ground, gn, supersonic, chassis)
        ball = np.array([f(src, "ball_x"), f(src, "ball_y"), f(src, "ball_z")])
        ballcam = r["cam_state"].startswith("CameraState_BallCam")
        # The camera's DeltaTime: logged when available. Otherwise 1/144 (the
        # frame cap) unless the wall clock shows a dropped frame; world time is
        # a float32 that is too coarse this long into a session.
        t = f(r, "wall_s")
        if "dt" in r and r["dt"] not in ("", "nan"):
            dt = f(r, "dt")
        elif prev_t is None or t - prev_t < 1.5 / 144.0:
            dt = 1.0 / 144.0
        else:
            dt = t - prev_t
        prev_t = t
        if i == 0:
            cam.set_state(ballcam, car)
            for _ in range(600):  # settle: the run starts after the car sat pinned
                pov = cam.update(car, ball, 1.0 / 144.0)
        cam.set_state(ballcam, car)
        pov = cam.update(car, ball, dt)
        out.append((r, pov))
    return meta, out


def errors(out):
    pe, de, re, fe, run = [], [], [], [], []
    for r, pov in out:
        rec_loc = np.array([float(r["cam_x"]), float(r["cam_y"]), float(r["cam_z"])])
        rec_rot = (int(float(r["cam_pitch"])), int(float(r["cam_yaw"])), int(float(r["cam_roll"])))
        pe.append(np.linalg.norm(pov.loc - rec_loc))
        a, b = axes(rec_rot), axes(pov.rot)
        de.append(math.degrees(math.acos(min(1.0, max(-1.0, a[0] @ b[0])))))
        re.append(abs(norm_axis(pov.rot[2] - rec_rot[2])) / DEG)
        fe.append(abs(pov.fov - float(r["cam_fov"])))
        run.append(r["running"] == "1")
    m = np.array(run)
    return {k: np.array(v)[m] for k, v in (("pos", pe), ("dir", de), ("roll", re), ("fov", fe))}


def main():
    args = sys.argv[1:]
    d = os.path.expanduser("~/.local/share/rl-trainer/recordings/latest")
    if args and os.path.isdir(args[0]):
        d, args = args[0], args[1:]
    names = args or sorted(f[:-4] for f in os.listdir(d) if f.endswith(".csv"))
    print(f"{'test':34} {'pos mean':>8} {'p95':>7} {'max':>7}  {'dir mean':>8} {'max':>6}  {'roll max':>8}  {'fov max':>7}")
    for n in names:
        _, out = replay(os.path.join(d, n + ".csv"))
        e = errors(out)
        if not len(e["pos"]):
            continue
        p = e["pos"]
        print(f"{n:34} {p.mean():8.2f} {np.percentile(p, 95):7.2f} {p.max():7.2f}  "
              f"{e['dir'].mean():8.3f} {e['dir'].max():6.2f}  {e['roll'].max():8.2f}  {e['fov'].max():7.3f}")


if __name__ == "__main__":
    main()
