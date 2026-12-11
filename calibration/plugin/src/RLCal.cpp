// RLCal: BakkesMod plugin for the calibration track (brief §12).
//
// Runs scripted tests in freeplay. Each test state-sets the car and ball,
// holds them while the camera settles, then drives the car with scripted
// inputs (optionally steering toward a target point) and records the real
// game camera, car and ball every rendered frame to CSV. The recordings are
// fitted offline against our camera model.
//
// Console / RCON commands:
//   rlcal_run all | <test> [<test>...]   run tests from data/rlcal/tests.rlcal
//   rlcal_stop                           abort the current run
//   rlcal_list                           log the test names
//   rlcal_ping                           check the plugin is loaded
//
// Progress is written to data/rlcal/status.txt so tools outside the game can
// poll it. Recordings go to data/rlcal/runs/<timestamp>/<test>.csv.
#include "Reflect.h"

#include "bakkesmod/plugin/bakkesmodplugin.h"
#include "bakkesmod/wrappers/canvaswrapper.h"
#include "bakkesmod/wrappers/Engine/WorldInfoWrapper.h"
#include "bakkesmod/wrappers/GameEvent/ServerWrapper.h"
#include "bakkesmod/wrappers/GameObject/BallWrapper.h"
#include "bakkesmod/wrappers/GameObject/CameraWrapper.h"
#include "bakkesmod/wrappers/GameObject/CarComponent/BoostWrapper.h"
#include "bakkesmod/wrappers/GameObject/CarComponent/DodgeComponentWrapper.h"
#include "bakkesmod/wrappers/GameObject/CarComponent/DoubleJumpComponentWrapper.h"
#include "bakkesmod/wrappers/GameObject/CarComponent/JumpComponentWrapper.h"
#include "bakkesmod/wrappers/GameObject/CarComponent/VehicleSimWrapper.h"
#include "bakkesmod/wrappers/GameObject/CarComponent/WheelWrapper.h"
#include "bakkesmod/wrappers/arraywrapper.h"
#include "bakkesmod/wrappers/GameObject/CarWrapper.h"
#include "bakkesmod/wrappers/GameObject/PriWrapper.h"
#include "bakkesmod/wrappers/GameObject/VehiclePickupWrapper.h"
#include "bakkesmod/wrappers/AIControllerWrapper.h"
#include "bakkesmod/wrappers/PlayerControllerWrapper.h"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <ctime>
#include <filesystem>
#include <fstream>
#include <map>
#include <optional>
#include <set>
#include <sstream>
#include <string>
#include <vector>

namespace fs = std::filesystem;

namespace {

constexpr float kPi = 3.14159265358979f;
constexpr float kUnrPerDeg = 65536.0f / 360.0f;

int deg_to_unr(float deg) { return static_cast<int>(std::lround(deg * kUnrPerDeg)); }

struct V3 {
    float x = 0, y = 0, z = 0;
};

float dot(V3 a, V3 b) { return a.x * b.x + a.y * b.y + a.z * b.z; }

// Unreal's FRotationMatrix axes (left-handed, Z up): forward, right, up.
void rot_axes(const Rotator& r, V3& fwd, V3& right, V3& up) {
    const float p = r.Pitch / kUnrPerDeg * kPi / 180.0f;
    const float y = r.Yaw / kUnrPerDeg * kPi / 180.0f;
    const float o = r.Roll / kUnrPerDeg * kPi / 180.0f;
    const float sp = std::sin(p), cp = std::cos(p);
    const float sy = std::sin(y), cy = std::cos(y);
    const float sr = std::sin(o), cr = std::cos(o);
    fwd = {cp * cy, cp * sy, sp};
    right = {sr * sp * cy - cr * sy, sr * sp * sy + cr * cy, -sr * cp};
    up = {-(cr * sp * cy + sr * sy), cy * sr - cr * sp * sy, cr * cp};
}

// One scripted stretch of input. `aim` replaces `steer` with a controller
// that turns the car toward a world point (works on walls and ceiling too,
// since it uses the car's own frame).
struct Segment {
    float duration = 0;
    // Length in physics ticks ("seg 12t ..."), counted by SetVehicleInput
    // calls, instead of seconds of game time. Game time only advances once
    // per rendered frame, so a time-based segment can end a tick early or
    // late when a frame holds several physics ticks; tick-based ones can't.
    int ticks = -1;
    // Set the boost amount (0-100) when the segment starts; only lasts in a
    // test with `boost` (otherwise the recorder refills it every tick).
    std::optional<float> setboost;
    float throttle = 0, steer = 0, pitch = 0, yaw = 0, roll = 0;
    bool boost = false, jump = false, handbrake = false;
    std::optional<V3> aim;
    bool aim_ball = false;
    float aim_gain = 3.0f;
    std::optional<bool> ballcam;  // set at segment start
    // Leave the game's own input alone (e.g. from a virtual gamepad) and
    // record it, instead of overriding it.
    bool manual = false;
    // `until onground | ballbelow Z | balldist D`: the segment also ends on
    // the first tick that starts with this true (car on the ground; ball
    // centre below z = Z and falling; ball centre within D uu of the car's
    // origin), so a pogo's jumps follow the ball wherever it really goes.
    enum class Until { None, OnGround, BallBelow, BallDist } until = Until::None;
    float until_value = 0;
};

struct Body {
    V3 pos;
    V3 rot;  // pitch, yaw, roll in degrees
    V3 vel;
    V3 angvel;  // rad/s
};

struct Test {
    std::string name;
    Body car{{0, 0, 17}, {}, {}, {}};
    Body ball{{3800, 4900, 93}, {}, {}, {}};
    bool ballcam = false;
    float settle = 1.5f;
    std::vector<Segment> segments;
    // Camera setting overrides for this test (fov, height, angle, distance,
    // stiffness, swivel_speed, transition_speed); the player's own settings
    // are restored when the run ends.
    std::map<std::string, float> camera;
    // Input setting overrides (steering_sensitivity, air_sensitivity,
    // dodge_threshold, deadzone), written by reflection every tick.
    std::map<std::string, float> input;
    // `boost N`: start with N boost (0-100) and let the game use and pick
    // it up (pads are reset at go). Without it boost is refilled every tick.
    std::optional<float> boost;
    // `carflags jumped|doublejumped...`: set the car's bJumped and
    // bDoubleJumped at go (e.g. a car placed in the air with no flip left).
    bool flag_jumped = false, flag_double_jumped = false;
    // `car2 ...`: a second car (a bot spawned on demand), held at this state
    // during the settle, with constant `car2input` for the whole run.
    std::optional<Body> car2;
    Segment car2_input;
    // `repeat N`: run the test N times in a row, recorded as <name>_01.. .
    int repeat = 1;
};

// Rocket League's soccar kickoff spawns for blue (RLBot wiki "Useful Game
// Values"; the same table as RocketSim's CAR_SPAWN_LOCATIONS_SOCCAR and
// rl_trainer::kickoff::Spawn): x, y, yaw in degrees. Blue faces +y, so its
// right is -x.
struct KickoffSpawn {
    const char* name;
    float x, y, yaw;
};
constexpr KickoffSpawn kKickoffSpawns[] = {
    {"diag_right", -2048, -2560, 45},  {"diag_left", 2048, -2560, 135},
    {"offcenter_right", -256, -3840, 90}, {"offcenter_left", 256, -3840, 90},
    {"center", 0, -4608, 90},
};
constexpr float kKickoffBoost = 100.0f / 3.0f;  // RL and RocketSim: a third of a tank
constexpr float kBallRestZ = 93.15f;             // RocketSim's BALL_REST_Z
constexpr float kCountdown = 3.0f;               // RL's kickoff countdown, seconds

std::string trim(const std::string& s) {
    const auto b = s.find_first_not_of(" \t\r\n");
    if (b == std::string::npos) return "";
    const auto e = s.find_last_not_of(" \t\r\n");
    return s.substr(b, e - b + 1);
}

// Parse the line-based test format (see calibration/tests/tests.rlcal).
std::vector<Test> parse_tests(std::istream& in, std::string& err) {
    std::vector<Test> tests;
    Test* cur = nullptr;
    std::string line;
    int lineno = 0;
    auto fail = [&](const std::string& msg) {
        err = "line " + std::to_string(lineno) + ": " + msg;
        return std::vector<Test>{};
    };
    while (std::getline(in, line)) {
        ++lineno;
        if (auto h = line.find('#'); h != std::string::npos) line.resize(h);
        line = trim(line);
        if (line.empty()) continue;
        std::istringstream ss(line);
        std::string kw;
        ss >> kw;
        auto read3 = [&](V3& v) { return static_cast<bool>(ss >> v.x >> v.y >> v.z); };
        auto read_body = [&](Body& b) {
            if (!read3(b.pos)) return false;
            std::string k;
            while (ss >> k) {
                if (k == "rot") { if (!read3(b.rot)) return false; }
                else if (k == "vel") { if (!read3(b.vel)) return false; }
                else if (k == "angvel") { if (!read3(b.angvel)) return false; }
                else return false;
            }
            return true;
        };
        if (kw == "test") {
            tests.emplace_back();
            cur = &tests.back();
            if (!(ss >> cur->name)) return fail("test needs a name");
            continue;
        }
        if (!cur) return fail("'" + kw + "' outside a test");
        if (kw == "end") { cur = nullptr; continue; }
        if (kw == "car") { if (!read_body(cur->car)) return fail("bad car line"); }
        else if (kw == "ball") { if (!read_body(cur->ball)) return fail("bad ball line"); }
        else if (kw == "ballcam") {
            std::string v; ss >> v;
            if (v != "on" && v != "off") return fail("ballcam on|off");
            cur->ballcam = v == "on";
        }
        else if (kw == "settle") { if (!(ss >> cur->settle)) return fail("bad settle"); }
        else if (kw == "camera") {
            std::string k; float v;
            while (ss >> k) {
                static const char* known[] = {"fov", "height", "angle", "distance", "stiffness",
                                              "swivel_speed", "transition_speed"};
                if (std::find(std::begin(known), std::end(known), k) == std::end(known))
                    return fail("unknown camera setting '" + k + "'");
                if (!(ss >> v)) return fail("bad value for camera " + k);
                cur->camera[k] = v;
            }
        }
        else if (kw == "input") {
            std::string k; float v;
            while (ss >> k) {
                static const char* known[] = {"steering_sensitivity", "air_sensitivity", "dodge_threshold",
                                              "deadzone"};
                if (std::find(std::begin(known), std::end(known), k) == std::end(known))
                    return fail("unknown input setting '" + k + "'");
                if (!(ss >> v)) return fail("bad value for input " + k);
                cur->input[k] = v;
            }
        }
        else if (kw == "repeat") {
            if (!(ss >> cur->repeat) || cur->repeat < 1 || cur->repeat > 999) return fail("repeat 1..999");
        }
        else if (kw == "kickoff") {
            // A kickoff as RL sets one up: car at the spawn on its wheels, ball
            // at rest on the centre spot, kickoff boost, and the 3 s countdown
            // as the settle (car held in place, no input acting). The first
            // scripted tick is "go". Later lines can override any of it.
            std::string name; ss >> name;
            auto it = std::find_if(std::begin(kKickoffSpawns), std::end(kKickoffSpawns),
                                   [&](const KickoffSpawn& k) { return name == k.name; });
            if (it == std::end(kKickoffSpawns)) return fail("unknown kickoff spawn '" + name + "'");
            cur->car = Body{{it->x, it->y, 17}, {0, it->yaw, 0}, {}, {}};
            cur->ball = Body{{0, 0, kBallRestZ}, {}, {}, {}};
            cur->boost = kKickoffBoost;
            cur->settle = kCountdown;
        }
        else if (kw == "boost") {
            float v;
            if (!(ss >> v) || v < 0 || v > 100) return fail("boost needs an amount 0-100");
            cur->boost = v;
        }
        else if (kw == "carflags") {
            std::string k;
            while (ss >> k) {
                if (k == "jumped") cur->flag_jumped = true;
                else if (k == "doublejumped") cur->flag_double_jumped = true;
                else return fail("unknown car flag '" + k + "'");
            }
        }
        else if (kw == "car2") {
            Body b;
            if (!read_body(b)) return fail("bad car2 line");
            cur->car2 = b;
        }
        else if (kw == "seg" || kw == "car2input") {
            Segment s;
            const bool car2 = kw == "car2input";
            if (!car2) {
                std::string d;
                if (!(ss >> d)) return fail("seg needs a duration");
                try {
                    size_t used = 0;
                    if (!d.empty() && d.back() == 't') {
                        s.ticks = std::stoi(d.substr(0, d.size() - 1), &used);
                        if (used != d.size() - 1 || s.ticks < 1) return fail("bad tick count '" + d + "'");
                    } else {
                        s.duration = std::stof(d, &used);
                        if (used != d.size()) return fail("bad duration '" + d + "'");
                    }
                } catch (...) { return fail("bad duration '" + d + "'"); }
            }
            std::string k;
            while (ss >> k) {
                bool ok = true;
                if (car2 && k != "throttle" && k != "steer" && k != "boost" && k != "handbrake")
                    return fail("car2input takes throttle, steer, boost, handbrake");
                if (k == "throttle") ok = static_cast<bool>(ss >> s.throttle);
                else if (k == "setboost") {
                    float v;
                    ok = static_cast<bool>(ss >> v) && v >= 0 && v <= 100;
                    s.setboost = v;
                }
                else if (k == "steer") ok = static_cast<bool>(ss >> s.steer);
                else if (k == "pitch") ok = static_cast<bool>(ss >> s.pitch);
                else if (k == "yaw") ok = static_cast<bool>(ss >> s.yaw);
                else if (k == "roll") ok = static_cast<bool>(ss >> s.roll);
                else if (k == "boost") s.boost = true;
                else if (k == "jump") s.jump = true;
                else if (k == "handbrake") s.handbrake = true;
                else if (k == "manual") s.manual = true;
                else if (k == "aim") {
                    std::string first; ss >> first;
                    if (first == "ball") s.aim_ball = true;
                    else {
                        V3 v; v.x = std::stof(first);
                        ok = static_cast<bool>(ss >> v.y >> v.z);
                        s.aim = v;
                    }
                }
                else if (k == "gain") ok = static_cast<bool>(ss >> s.aim_gain);
                else if (k == "ballcam") {
                    std::string v; ss >> v;
                    ok = v == "on" || v == "off";
                    s.ballcam = v == "on";
                }
                else if (k == "until" && !car2) {
                    std::string c; ss >> c;
                    if (c == "onground") s.until = Segment::Until::OnGround;
                    else if (c == "ballbelow") { s.until = Segment::Until::BallBelow; ok = static_cast<bool>(ss >> s.until_value); }
                    else if (c == "balldist") { s.until = Segment::Until::BallDist; ok = static_cast<bool>(ss >> s.until_value); }
                    else return fail("until onground | ballbelow Z | balldist D");
                }
                else return fail("unknown seg key '" + k + "'");
                if (!ok) return fail("bad value for '" + k + "'");
            }
            if (car2) cur->car2_input = s;
            else cur->segments.push_back(s);
        }
        else return fail("unknown keyword '" + kw + "'");
    }
    if (cur) return fail("missing 'end' for test " + cur->name);
    return tests;
}

Vector to_vec(V3 v) { return Vector(v.x, v.y, v.z); }
Rotator to_rot(V3 deg) { return Rotator(deg_to_unr(deg.x), deg_to_unr(deg.y), deg_to_unr(deg.z)); }

std::string timestamp() {
    std::time_t t = std::time(nullptr);
    std::tm tm{};
    localtime_s(&tm, &t);
    char buf[32];
    std::strftime(buf, sizeof buf, "%Y%m%d-%H%M%S", &tm);
    return buf;
}

}  // namespace

class RLCal final : public BakkesMod::Plugin::BakkesModPlugin {
    enum class Phase { Idle, Settle, Run };

    std::vector<Test> queue_;
    size_t queue_pos_ = 0;
    fs::path run_dir_;

    Phase phase_ = Phase::Idle;
    float phase_start_ = 0;   // game time (s) the phase began
    size_t seg_ = 0;
    float seg_start_ = 0;
    int seg_ticks_ = 0;        // Run ticks spent in the current segment
    bool spawned_bot_ = false; // we spawned the second car (removed when no longer needed)
    // Free play's unlimited boost is the boost component's UnlimitedBoostRefCount;
    // `boost N` tests zero it at go and put it back when the test ends.
    int unlimited_saved_ = -1;  // the count before we zeroed it, -1 = untouched
    float car2_wait_ = 0;      // game time we began waiting for the second car
    bool ballcam_release_pending_ = false;
    int ballcam_retry_ticks_ = 0;
    ControllerInput last_input_{};
    long ticks_ = 0;           // input-hook calls since the test began
    long frames_ = 0;
    std::chrono::steady_clock::time_point wall_start_;
    std::string rows_;         // CSV body, written when the test ends
    std::string phys_;         // per-physics-tick rows (<test>.phys.csv)
    std::optional<ProfileCameraSettings> saved_camera_;  // player's, restored at the end

    // GetGameEventAsServer() is null in freeplay on current builds;
    // GetCurrentGameState() returns the local match.
    // Neither works under BakkesMod 229 on this build (its game-state
    // detection reports "not in game"), so fall back to the car's own game
    // event, which is the freeplay match.
    ServerWrapper server() {
        ServerWrapper s = gameWrapper->GetGameEventAsServer();
        if (!s.IsNull()) return s;
        s = gameWrapper->GetCurrentGameState();
        if (!s.IsNull()) return s;
        CarWrapper car = gameWrapper->GetLocalCar();
        if (car.IsNull()) return ServerWrapper(0);
        GameEventWrapper ev = car.GetGameEvent();
        return ServerWrapper(ev.IsNull() ? 0 : ev.memory_address);
    }

    fs::path data_dir() { return gameWrapper->GetDataFolder() / "rlcal"; }

    void status(const std::string& s) {
        std::ofstream(data_dir() / "status.txt", std::ios::trunc) << s << "\n";
        cvarManager->log("rlcal: " + s);
    }

public:
    void onLoad() override {
        fs::create_directories(data_dir());
        status("idle");

        cvarManager->registerNotifier("rlcal_ping",
            [this](std::vector<std::string>) { cvarManager->log("rlcal: pong"); },
            "Check that RLCal is loaded", PERMISSION_ALL);
        cvarManager->registerNotifier("rlcal_debug",
            [this](std::vector<std::string>) {
                gameWrapper->Execute([this](GameWrapper* gw) {
                    std::ostringstream o;
                    o << "ingame=" << gw->IsInGame() << " freeplay=" << gw->IsInFreeplay()
                      << " online=" << gw->IsInOnlineGame() << " replay=" << gw->IsInReplay()
                      << " server_null=" << gw->GetGameEventAsServer().IsNull()
                      << " state_null=" << gw->GetCurrentGameState().IsNull();
                    CarWrapper car = gw->GetLocalCar();
                    o << " car_null=" << car.IsNull();
                    ServerWrapper srv = server();
                    o << " fallback_server_null=" << srv.IsNull();
                    if (!srv.IsNull()) {
                        BallWrapper b = srv.GetBall();
                        o << " ball_null=" << b.IsNull();
                        if (!b.IsNull()) {
                            Vector l = b.GetLocation();
                            o << " ball=(" << l.X << "," << l.Y << "," << l.Z << ")";
                        }
                    }
                    if (!car.IsNull()) {
                        Vector l = car.GetLocation();
                        o << " car=(" << l.X << "," << l.Y << "," << l.Z << ")";
                    }
                    CameraWrapper cam = gw->GetCamera();
                    o << " cam_null=" << cam.IsNull();
                    if (!cam.IsNull()) {
                        Vector l = cam.GetLocation();
                        o << " cam=(" << l.X << "," << l.Y << "," << l.Z << ") state=" << cam.GetCameraState();
                    }
                    status("debug " + o.str());
                });
            },
            "Log what RLCal can see", PERMISSION_ALL);
        cvarManager->registerNotifier("rlcal_reflect",
            [this](std::vector<std::string> args) {
                gameWrapper->Execute([this, args](GameWrapper*) { reflect_dump(args); });
            },
            "Dump the camera's Unreal reflection data to data/rlcal/reflect.txt", PERMISSION_ALL);
        cvarManager->registerNotifier("rlcal_script",
            [this](std::vector<std::string> args) {
                gameWrapper->Execute([this, args](GameWrapper*) { script_dump(args); });
            },
            "Dump UnrealScript bytecode of classes (and their supers) plus object/name tables", PERMISSION_ALL);
        cvarManager->registerNotifier("rlcal_mark",
            [this](std::vector<std::string> args) {
                const float v = args.size() > 1 ? std::strtof(args[1].c_str(), nullptr) : NAN;
                gameWrapper->Execute([this, v](GameWrapper*) { mark_ = v; });
            },
            "Tag the following recorded rows with a number (e.g. the raw stick value being sent)",
            PERMISSION_ALL);
        cvarManager->registerNotifier("rlcal_list",
            [this](std::vector<std::string>) {
                std::string err;
                for (auto& t : load_tests(err)) cvarManager->log("rlcal test: " + t.name);
                if (!err.empty()) cvarManager->log("rlcal: " + err);
            },
            "List RLCal tests", PERMISSION_ALL);
        cvarManager->registerNotifier("rlcal_run",
            // RCON commands arrive off the game thread; run on it.
            [this](std::vector<std::string> args) {
                gameWrapper->Execute([this, args](GameWrapper*) { start(args); });
            },
            "Run RLCal tests: rlcal_run all | <name>...", PERMISSION_ALL);
        cvarManager->registerNotifier("rlcal_stop",
            [this](std::vector<std::string>) {
                gameWrapper->Execute([this](GameWrapper*) { stop("stopped"); });
            },
            "Abort the RLCal run", PERMISSION_ALL);

        gameWrapper->HookEventWithCaller<CarWrapper>("Function TAGame.Car_TA.SetVehicleInput",
            [this](CarWrapper car, void* params, std::string) { on_input(car, params); });
        // Ball touches, logged on the next physics row (see log_physics).
        gameWrapper->HookEventWithCaller<CarWrapper>("Function TAGame.Car_TA.OnHitBall",
            [this](CarWrapper car, void* params, std::string) { on_hit_ball(car, params); });
        gameWrapper->HookEventWithCaller<BallWrapper>("Function TAGame.Ball_TA.OnCarTouch",
            [this](BallWrapper, void* params, std::string) { on_car_touch(params); });
        // Boost pad pickups and respawns (after the call, so bPickedUp is the new
        // state). SetPickedUp and ApplyCarImpactForces never reach a hook here
        // (probed 2026-12-10); OnPickUp, OnSpawn, BumpCar and Demolish do.
        gameWrapper->HookEventWithCallerPost<ActorWrapper>("Function TAGame.VehiclePickup_TA.OnPickUp",
            [this](ActorWrapper pad, void*, std::string) { on_pickup(pad, 1); });
        gameWrapper->HookEventWithCallerPost<ActorWrapper>("Function TAGame.VehiclePickup_TA.OnSpawn",
            [this](ActorWrapper pad, void*, std::string) { on_pickup(pad, 0); });
        // Goals and the ball hitting the world (floor, walls, posts, ceiling).
        gameWrapper->HookEventWithCaller<BallWrapper>("Function TAGame.Ball_TA.OnHitGoal",
            [this](BallWrapper, void*, std::string) { if (phase_ == Phase::Run) ++goals_; });
        gameWrapper->HookEventWithCaller<BallWrapper>("Function TAGame.Ball_TA.EventHitWorld",
            [this](BallWrapper, void* params, std::string) { on_ball_world(params); });
        // Car-car bumps, from the car that bumps, and demolitions, on the victim.
        gameWrapper->HookEventWithCaller<CarWrapper>("Function TAGame.Car_TA.BumpCar",
            [this](CarWrapper car, void* params, std::string) { on_car_impact(car, params); });
        gameWrapper->HookEventWithCaller<CarWrapper>("Function TAGame.Car_TA.Demolish",
            [this](CarWrapper car, void*, std::string) { on_demolish(car); });
        // Probes: candidate hooks for events whose function is uncertain; the
        // calls each got during a test go in its phys.csv header (# probe ...).
        for (const char* fn : kProbes) {
            const std::string name = fn;
            gameWrapper->HookEvent(name, [this, name](std::string) {
                if (phase_ != Phase::Run) return;
                auto& pr = probes_[name];
                if (pr.first++ == 0) pr.second = ticks_;
            });
        }
        gameWrapper->RegisterDrawable([this](CanvasWrapper canvas) { on_frame(canvas); });
    }

    void onUnload() override {
        if (phase_ != Phase::Idle) stop("unloaded");
    }

private:
    std::vector<Test> load_tests(std::string& err) {
        std::ifstream in(data_dir() / "tests.rlcal");
        if (!in) { err = "cannot open tests.rlcal"; return {}; }
        return parse_tests(in, err);
    }

    void start(const std::vector<std::string>& args) {
        if (phase_ != Phase::Idle) { cvarManager->log("rlcal: already running"); return; }
        // IsInFreeplay()/IsInGame() report false under BakkesMod 229 here; what we need is a
        // local (offline) server with our car in it.
        const bool online = gameWrapper->IsInOnlineGame();
        const bool no_server = server().IsNull();
        const bool no_car = gameWrapper->GetLocalCar().IsNull();
        if (online || no_server || no_car) {
            status(std::string("error: not in an offline match (load freeplay):") +
                   (online ? " online" : "") + (no_server ? " no-server" : "") + (no_car ? " no-car" : ""));
            return;
        }
        std::string err;
        auto all = load_tests(err);
        if (!err.empty()) { status("error: " + err); return; }
        queue_.clear();
        if (args.size() < 2 || args[1] == "all") queue_ = all;
        else {
            for (size_t i = 1; i < args.size(); ++i) {
                auto it = std::find_if(all.begin(), all.end(), [&](const Test& t) { return t.name == args[i]; });
                if (it == all.end()) { status("error: no test '" + args[i] + "'"); return; }
                queue_.push_back(*it);
            }
        }
        if (queue_.empty()) { status("error: no tests"); return; }
        // Expand `repeat`: one recording per run.
        std::vector<Test> expanded;
        for (const Test& t : queue_) {
            if (t.repeat <= 1) { expanded.push_back(t); continue; }
            for (int k = 1; k <= t.repeat; ++k) {
                Test c = t;
                char suffix[8];
                std::snprintf(suffix, sizeof suffix, "_%02d", k);
                c.name += suffix;
                expanded.push_back(c);
            }
        }
        queue_ = std::move(expanded);
        run_dir_ = data_dir() / "runs" / timestamp();
        fs::create_directories(run_dir_);
        queue_pos_ = 0;
        begin_test();
    }

    std::map<std::string, float> saved_input_;
    float mark_ = NAN;

    reflect::Reflector refl_;
    bool refl_ready_ = false;

    bool ensure_reflect(std::ostream& out) {
        if (refl_ready_) return true;
        CameraWrapper cam = gameWrapper->GetCamera();
        if (cam.IsNull()) { out << "no camera\n"; return false; }
        std::string log;
        bool ok = refl_.init(cam.memory_address, "Camera", log);
        out << log;
        if (!ok) return false;
        ok = refl_.probe_properties(cam.memory_address, "SwivelFastSpeed", cam.GetSwivelFastSpeed(), log);
        out << log;
        refl_ready_ = ok;
        return ok;
    }

    // Offset of a named property on an object's class (and supers), cached
    // per class. -1 when absent or reflection isn't ready.
    std::map<std::pair<uintptr_t, std::string>, int> offsets_;
    int off(uintptr_t obj, const char* name) {
        if (!refl_ready_ || !obj) return -1;
        uintptr_t cls = refl_.obj_class(obj);
        auto key = std::make_pair(cls, std::string(name));
        if (auto it = offsets_.find(key); it != offsets_.end()) return it->second;
        int o = -1;
        for (const auto& p : refl_.properties(cls))
            if (p.name == name) { o = p.offset; break; }
        offsets_[key] = o;
        return o;
    }
    uintptr_t ptr_at(uintptr_t obj, const char* name) {
        int o = off(obj, name);
        return o < 0 ? 0 : reflect::read<uintptr_t>(obj + o).value_or(0);
    }
    template <int N>
    void floats_at(std::string& row, uintptr_t base, int o) {
        char b[32];
        for (int i = 0; i < N; ++i) {
            float v = (o < 0 || !base) ? NAN : reflect::read<float>(base + o + 4 * i).value_or(NAN);
            std::snprintf(b, sizeof b, ",%.5g", v);
            row += b;
        }
    }
    template <int N>
    void ints_at(std::string& row, uintptr_t base, int o) {
        char b[32];
        for (int i = 0; i < N; ++i) {
            if (o < 0 || !base) { row += ",nan"; continue; }
            std::snprintf(b, sizeof b, ",%d", reflect::read<int32_t>(base + o + 4 * i).value_or(0));
            row += b;
        }
    }

    static constexpr const char* kInternalsHeader =
        ",gn_x,gn_y,gn_z,supersonic,jump_active,chassis_pitch,chassis_yaw,chassis_roll"
        ",st_blend,st_gn_x,st_gn_y,st_gn_z,st_focus_x,st_focus_y,st_focus_z"
        ",st_foff_x,st_foff_y,st_foff_z,st_dist,st_rg_pitch,st_rg_yaw,st_rg_roll,st_rw_pitch,st_rw_yaw,st_rw_roll"
        ",pre_focus_x,pre_focus_y,pre_focus_z,pre_pitch,pre_yaw,pre_roll,pre_dist,pre_fov,pre_x,pre_y,pre_z"
        ",post_focus_x,post_focus_y,post_focus_z,post_pitch,post_yaw,post_roll,post_dist,post_fov,post_x,post_y,post_z"
        ",trans_remaining,dt"
        ",vs_throttle,vs_steer,vs_brake,vs_handbrake,dodge_dir_x,dodge_dir_y,dodge_dir_z,mark"
        ",spr_disp_x,spr_disp_y,spr_disp_z,spr_mass_x,spr_mass_y,spr_mass_z,spr_mvel_x,spr_mvel_y,spr_mvel_z";

    // Inputs the camera reads from the car and the camera's own state, read
    // by reflection. Columns follow kInternalsHeader; nan where unavailable.
    std::string internals(CarWrapper& car, CameraWrapper& cam) {
        std::string row;
        char b[128];
        Vector gn = car.GetGroundNormal();
        JumpComponentWrapper jump = car.GetJumpComponent();
        std::snprintf(b, sizeof b, ",%.5f,%.5f,%.5f,%d,%d", gn.X, gn.Y, gn.Z, car.GetbSuperSonic() ? 1 : 0,
                      (!jump.IsNull() && jump.GetbActive()) ? 1 : 0);
        row += b;
        if (!refl_ready_) {
            std::ostringstream ignore;
            ensure_reflect(ignore);
        }
        uintptr_t c = car.memory_address;
        uintptr_t spring = ptr_at(ptr_at(c, "CarMesh"), "ChassisSpringControl");
        ints_at<3>(row, spring, off(spring, "BoneRotation"));

        uintptr_t camo = cam.memory_address;
        uintptr_t blender = ptr_at(camo, "Blender");
        uintptr_t st = ptr_at(blender, "CameraState");
        bool car_state = st && off(st, "FocusInterp") >= 0;
        uintptr_t sb = car_state ? st : 0;
        floats_at<1>(row, sb, off(sb, "AirGroundBlend"));
        floats_at<3>(row, sb, off(sb, "GroundNormal"));
        int fi = off(sb, "FocusInterp"), fo = off(sb, "FocusOffsetInterp"), di = off(sb, "DistanceInterp");
        floats_at<3>(row, sb, fi < 0 ? -1 : fi + 8);  // InterpVector.Location
        floats_at<3>(row, sb, fo < 0 ? -1 : fo + 8);
        floats_at<1>(row, sb, di < 0 ? -1 : di + 8);
        ints_at<3>(row, sb, off(sb, "InterpRotationGround"));
        ints_at<3>(row, sb, off(sb, "InterpRotationWall"));
        for (const char* pov : {"PreProcessPOV", "PostProcessPOV"}) {  // Camera_X.CameraOrientation
            int o = off(camo, pov);
            floats_at<3>(row, camo, o);
            ints_at<3>(row, camo, o < 0 ? -1 : o + 0xc);
            floats_at<5>(row, camo, o < 0 ? -1 : o + 0x18);
        }
        int tr = off(blender, "Transition");
        floats_at<1>(row, blender, tr < 0 ? -1 : tr + 0x18);  // CameraTransition.RemainingTime
        uintptr_t wi = car.GetWorldInfo().memory_address;
        floats_at<1>(row, wi, off(wi, "DeltaSeconds"));  // the frame's DeltaTime
        uintptr_t vs = ptr_at(c, "VehicleSim");
        int ot = off(vs, "OutputThrottle");
        floats_at<4>(row, vs, ot);  // OutputThrottle, OutputSteer, OutputBrake, OutputHandbrake
        uintptr_t dodge = ptr_at(c, "DodgeComponent");
        floats_at<3>(row, dodge, off(dodge, "DodgeDirection"));
        std::snprintf(b, sizeof b, ",%.5g", mark_);
        row += b;
        // The chassis spring's own state (SimpleSpringComponent_TA), so the
        // camera's chassis bounce can be fitted without guessing.
        uintptr_t ssc = chassis_spring_component(car);
        floats_at<3>(row, ssc, off(ssc, "Displacement"));
        floats_at<3>(row, ssc, off(ssc, "MassLocation"));
        floats_at<3>(row, ssc, off(ssc, "MassVelocity"));
        return row;
    }

    uintptr_t chassis_spring_component(CarWrapper& car) {
        return ptr_at(ptr_at(car.memory_address, "CarMesh"), "ChassisSpringComponent");
    }

    // "# chassis_spring ..." header line: the car's SimpleSpringSettings
    // (ChassisSpringComponent.Spring) and the bone control's mapping
    // (ChassisSpringControl: SpringToPitch/Yaw/Roll, RotationMin/Max).
    std::string chassis_spring_header(CarWrapper& car) {
        std::ostringstream ignore;
        if (!ensure_reflect(ignore)) return "# chassis_spring unavailable\n";
        std::string h = "# chassis_spring";
        auto vec = [&](const char* name, uintptr_t base, int o) {
            h += std::string(" ") + name + "=";
            std::string v;
            floats_at<3>(v, base, o);
            h += v.substr(1);  // drop the leading comma
        };
        auto rot = [&](const char* name, uintptr_t base, int o) {
            h += std::string(" ") + name + "=";
            std::string v;
            ints_at<3>(v, base, o);
            h += v.substr(1);
        };
        uintptr_t ssc = chassis_spring_component(car);
        int sp = off(ssc, "Spring");  // SimpleSpringSettings (TAGame._Types_TA)
        auto at = [&](int field) { return sp < 0 ? -1 : sp + field; };
        vec("strength", ssc, at(0));
        vec("damping", ssc, at(12));
        vec("max_disp", ssc, at(24));
        h += " use_min_disp=" + std::to_string(sp < 0 || !ssc ? -1 : reflect::read<int32_t>(ssc + sp + 36).value_or(-1) & 1);
        vec("min_disp", ssc, at(40));
        std::string m;
        floats_at<1>(m, ssc, at(52));
        h += " mass=" + m.substr(1);
        vec("mass_offset", ssc, at(56));
        m.clear();
        floats_at<1>(m, ssc, at(68));
        h += " max_speed=" + m.substr(1);
        uintptr_t ctl = ptr_at(ptr_at(car.memory_address, "CarMesh"), "ChassisSpringControl");
        vec("to_pitch", ctl, off(ctl, "SpringToPitch"));
        vec("to_yaw", ctl, off(ctl, "SpringToYaw"));
        vec("to_roll", ctl, off(ctl, "SpringToRoll"));
        rot("rot_min", ctl, off(ctl, "RotationMin"));
        rot("rot_max", ctl, off(ctl, "RotationMax"));
        h += " ctl_spring_is_component=" + std::to_string(ptr_at(ctl, "SpringComponent") == ssc ? 1 : 0);
        h += " ctl_class=" + (ctl ? refl_.class_name(ctl) : std::string("null"));
        return h + "\n";
    }

    void dump_object(std::ostream& out, uintptr_t obj) {
        out << "\n=== " << refl_.full_name(obj) << " [" << refl_.class_name(obj) << "] @ 0x" << std::hex
            << obj << std::dec << "\n";
        for (const auto& p : refl_.properties(refl_.obj_class(obj)))
            out << "  +0x" << std::hex << p.offset << std::dec << " " << p.owner << "." << p.name << " : "
                << p.type << " = " << refl_.value(obj, p) << "\n";
    }

    // rlcal_reflect [extra name filters...]
    void reflect_dump(const std::vector<std::string>& args) {
        std::ofstream out(data_dir() / "reflect.txt", std::ios::trunc);
        if (!ensure_reflect(out)) { status("reflect: failed, see reflect.txt"); return; }
        CameraWrapper cam = gameWrapper->GetCamera();
        dump_object(out, cam.memory_address);

        // The camera's state objects and config, followed through its fields.
        auto prop = [&](uintptr_t obj, const std::string& name) -> std::optional<reflect::Reflector::Prop> {
            for (const auto& p : refl_.properties(refl_.obj_class(obj)))
                if (p.name == name) return p;
            return std::nullopt;
        };
        if (auto st = prop(cam.memory_address, "States")) {
            uintptr_t data = reflect::read<uintptr_t>(cam.memory_address + st->offset).value_or(0);
            int n = reflect::read<int32_t>(cam.memory_address + st->offset + 8).value_or(0);
            for (int i = 0; i < n && i < 64; ++i) {
                uintptr_t so = reflect::read<uintptr_t>(data + 8ull * i).value_or(0);
                if (so && refl_.is_object(so)) dump_object(out, so);
            }
        }
        for (const char* f : {"CameraConfig", "CameraSettings"}) {
            if (auto p = prop(cam.memory_address, f)) {
                uintptr_t o = reflect::read<uintptr_t>(cam.memory_address + p->offset).value_or(0);
                if (o && refl_.is_object(o)) dump_object(out, o);
            }
        }
        // Struct definitions used by camera classes.
        for (uintptr_t ob : refl_.find_objects("Camera", 5000)) {
            if (refl_.class_name(ob) != "ScriptStruct") continue;
            out << "\n=== struct " << refl_.full_name(ob) << "\n";
            for (uintptr_t c : refl_.children(ob)) {
                reflect::Reflector::Prop p;
                p.name = refl_.obj_name(c);
                p.type = refl_.class_name(c);
                p.offset = reflect::read<int32_t>(c + refl_.layout().prop_offset).value_or(-1);
                p.size = reflect::read<int32_t>(c + refl_.layout().prop_size).value_or(0);
                out << "  +0x" << std::hex << p.offset << std::dec << " " << p.name << " : " << p.type
                    << " (" << p.size << ")\n";
            }
        }
        // Raw headers of a few camera functions (to locate flags/bytecode).
        for (uintptr_t ob : refl_.find_objects("CameraState_Car_TA.Update", 50)) {
            if (refl_.class_name(ob) != "Function") continue;
            out << "\n=== function " << refl_.full_name(ob) << " raw:";
            for (int off = 0x60; off < 0x180; off += 8) {
                if (off % 0x20 == 0) out << "\n  +0x" << std::hex << off << ":";
                out << " " << std::hex << reflect::read<uint64_t>(ob + off).value_or(0);
            }
            out << std::dec << "\n";
        }

        std::vector<std::string> filters = {"CameraState", "CameraSettingsActor", "CameraStateBlender"};
        for (size_t i = 1; i < args.size(); ++i) filters.push_back(args[i]);
        for (const auto& f : filters) {
            for (uintptr_t ob : refl_.find_objects(f, 5000)) {
                std::string cls = refl_.class_name(ob);
                if (cls == "Class") {
                    out << "\n=== class " << refl_.full_name(ob) << " children:";
                    for (uintptr_t c : refl_.children(ob))
                        out << " " << refl_.obj_name(c) << "(" << refl_.class_name(c) << ")";
                    out << "\n";
                } else if (cls == "Function" || cls == "State" || cls.find("Property") != std::string::npos) {
                    continue;
                } else {
                    dump_object(out, ob);
                }
            }
        }
        out.flush();
        status("reflect: wrote reflect.txt");
    }

    // UFunction layout on this build (found from the reflect dump):
    // Script TArray<uint8> at +0x98, FunctionFlags at +0x130, iNative at +0x138.
    static constexpr int kScript = 0x98, kFuncFlags = 0x130, kNative = 0x138;

    // rlcal_script <ClassName>...: bytecode of every function in those
    // classes and their supers, plus the object and name tables to resolve
    // pointers and names inside the bytecode offline.
    void script_dump(const std::vector<std::string>& args) {
        std::ofstream log(data_dir() / "script_log.txt", std::ios::trunc);
        if (!ensure_reflect(log)) { status("script: reflect failed"); return; }
        const auto& L = refl_.layout();
        fs::path dir = data_dir() / "script";
        fs::create_directories(dir);

        // Object table.
        {
            std::ofstream o(dir / "objects.tsv", std::ios::trunc);
            o << "index\taddr\tclass\tname\tnative\tflags\n";
            int n = refl_.object_count();
            for (int i = 0; i < n; ++i) {
                uintptr_t ob = refl_.object_at(i);
                if (!ob || !reflect::readable(ob, 0x60)) continue;
                std::string cls = refl_.class_name(ob);
                o << i << "\t" << std::hex << ob << std::dec << "\t" << cls << "\t" << refl_.full_name(ob);
                if (cls == "Function") {
                    o << "\t" << reflect::read<uint16_t>(ob + kNative).value_or(0) << "\t" << std::hex
                      << reflect::read<uint64_t>(ob + kFuncFlags).value_or(0) << std::dec;
                } else if (cls.size() > 8 && cls.compare(cls.size() - 8, 8, "Property") == 0) {
                    o << "\t\t\toffset=" << reflect::read<int32_t>(ob + L.prop_offset).value_or(-1);
                }
                o << "\n";
            }
        }
        // Name table.
        {
            std::ofstream o(dir / "names.tsv", std::ios::trunc);
            for (int i = 0; i < 2'000'000; ++i) {
                std::string nm = refl_.name(i);
                if (nm.empty() && i > 200000) break;
                o << i << "\t" << nm << "\n";
            }
        }
        // Bytecode.
        std::ofstream o(dir / "functions.txt", std::ios::trunc);
        std::set<uintptr_t> done;
        for (size_t a = 1; a < args.size(); ++a) {
            for (uintptr_t cls : refl_.find_objects(args[a], 100000)) {
                if (refl_.class_name(cls) != "Class" || refl_.obj_name(cls) != args[a]) continue;
                for (uintptr_t c = cls; c && refl_.is_object(c) && !done.count(c);
                     c = reflect::read<uintptr_t>(c + L.struct_super).value_or(0)) {
                    done.insert(c);
                    for (uintptr_t f : refl_.children(c)) {
                        std::string fc = refl_.class_name(f);
                        if (fc != "Function" && fc != "State") continue;
                        uintptr_t data = reflect::read<uintptr_t>(f + kScript).value_or(0);
                        int32_t len = reflect::read<int32_t>(f + kScript + 8).value_or(0);
                        o << "FUNCTION " << std::hex << f << std::dec << " " << refl_.full_name(f)
                          << " native=" << reflect::read<uint16_t>(f + kNative).value_or(0) << " flags=" << std::hex
                          << reflect::read<uint64_t>(f + kFuncFlags).value_or(0) << std::dec << " len=" << len << "\n";
                        for (uintptr_t p : refl_.children(f)) {
                            o << "  LOCAL " << std::hex << p << std::dec << " " << refl_.obj_name(p) << " "
                              << refl_.class_name(p) << " offset="
                              << reflect::read<int32_t>(p + L.prop_offset).value_or(-1) << "\n";
                        }
                        o << "  CODE ";
                        if (len > 0 && len < 1'000'000 && reflect::readable(data, len)) {
                            const auto* b = reinterpret_cast<const uint8_t*>(data);
                            char hx[3];
                            for (int32_t i = 0; i < len; ++i) { std::snprintf(hx, 3, "%02x", b[i]); o << hx; }
                        }
                        o << "\n";
                    }
                }
            }
        }
        status("script: wrote " + dir.string());
    }

    void apply_camera_overrides() {
        CameraWrapper cam = gameWrapper->GetCamera();
        if (cam.IsNull()) return;
        if (!saved_camera_) {
            saved_camera_ = cam.GetCameraSettings();
            const auto& c = *saved_camera_;
            cvarManager->log("rlcal: saved player camera fov=" + std::to_string(c.FOV) + " height=" +
                             std::to_string(c.Height) + " angle=" + std::to_string(c.Pitch) + " distance=" +
                             std::to_string(c.Distance) + " stiffness=" + std::to_string(c.Stiffness) +
                             " swivel=" + std::to_string(c.SwivelSpeed) + " transition=" +
                             std::to_string(c.TransitionSpeed));
        }
        ProfileCameraSettings c = *saved_camera_;
        for (const auto& [k, v] : test().camera) {
            if (k == "fov") c.FOV = v;
            else if (k == "height") c.Height = v;
            else if (k == "angle") c.Pitch = v;
            else if (k == "distance") c.Distance = v;
            else if (k == "stiffness") c.Stiffness = v;
            else if (k == "swivel_speed") c.SwivelSpeed = v;
            else if (k == "transition_speed") c.TransitionSpeed = v;
        }
        cam.SetCameraSettings(c);
    }

    // Address of each input setting the game reads, found by reflection.
    std::map<std::string, uintptr_t> input_setting_addrs(CarWrapper& car) {
        std::map<std::string, uintptr_t> a;
        std::ostringstream ignore;
        if (car.IsNull() || !ensure_reflect(ignore)) return a;
        auto field = [&](uintptr_t obj, const char* name) -> uintptr_t {
            int o = off(obj, name);
            return (obj && o >= 0) ? obj + o : 0;
        };
        uintptr_t c = car.memory_address;
        a["steering_sensitivity"] = field(ptr_at(c, "VehicleSim"), "SteeringSensitivity");
        a["air_sensitivity"] = field(ptr_at(c, "AirControlComponent"), "AirControlSensitivity");
        a["dodge_threshold"] = field(ptr_at(c, "DodgeComponent"), "DodgeInputThreshold");
        // The replicated copy on the player (PRI_TA), which the component may copy from.
        PriWrapper pri = car.GetPRI();
        a["dodge_threshold_pri"] = pri.IsNull() ? 0 : field(pri.memory_address, "DodgeInputThreshold");
        PlayerControllerWrapper pc = gameWrapper->GetPlayerController();
        a["deadzone"] = pc.IsNull() ? 0 : field(ptr_at(pc.memory_address, "PlayerInput"), "GamepadDeadzone");
        return a;
    }
    static float read_f(uintptr_t a) { return a ? reflect::read<float>(a).value_or(NAN) : NAN; }
    static void write_f(uintptr_t a, float v) {
        if (a && reflect::readable(a, 4)) *reinterpret_cast<float*>(a) = v;
    }

    // Applied every tick: the game may rewrite these from the profile.
    void apply_input_overrides(CarWrapper& car) {
        if (test().input.empty() && saved_input_.empty()) return;
        auto addrs = input_setting_addrs(car);
        if (saved_input_.empty())
            for (const auto& [k, a] : addrs) saved_input_[k] = read_f(a);
        for (const auto& [k, a] : addrs) {
            const std::string key = k == "dodge_threshold_pri" ? "dodge_threshold" : k;
            auto it = test().input.find(key);
            float want = it != test().input.end() ? it->second : saved_input_[k];
            if (!std::isnan(want) && read_f(a) != want) write_f(a, want);
        }
    }

    void restore_input() {
        if (saved_input_.empty()) return;
        CarWrapper car = gameWrapper->GetLocalCar();
        for (const auto& [k, a] : input_setting_addrs(car))
            if (auto it = saved_input_.find(k); it != saved_input_.end() && !std::isnan(it->second))
                write_f(a, it->second);
        saved_input_.clear();
    }

    // The per-key deadzone entries (PlayerInput_X.GamepadDeadzones):
    // key:type:deadzone, ';'-separated.
    std::string gamepad_deadzones() {
        PlayerControllerWrapper pc = gameWrapper->GetPlayerController();
        if (pc.IsNull() || !refl_ready_) return "";
        uintptr_t pi = ptr_at(pc.memory_address, "PlayerInput");
        int o = off(pi, "GamepadDeadzones");
        if (!pi || o < 0) return "";
        uintptr_t data = reflect::read<uintptr_t>(pi + o).value_or(0);
        int n = reflect::read<int32_t>(pi + o + 8).value_or(0);
        std::string out;
        // GamepadDeadzoneSettings: Key (FName, 8), Type (byte), Deadzone (float); 16 bytes.
        for (int i = 0; i < n && i < 64 && data; ++i) {
            uintptr_t e = data + 16ull * i;
            int32_t name = reflect::read<int32_t>(e).value_or(0);
            int type = reflect::read<uint8_t>(e + 8).value_or(0);
            float dz = reflect::read<float>(e + 12).value_or(NAN);
            out += (out.empty() ? "" : ";") + refl_.name(name) + ":" + std::to_string(type) + ":" +
                   std::to_string(dz);
        }
        return out;
    }

    void restore_camera() {
        if (!saved_camera_) return;
        CameraWrapper cam = gameWrapper->GetCamera();
        if (!cam.IsNull()) cam.SetCameraSettings(*saved_camera_);
        saved_camera_.reset();
    }

    // The second car: the first car in the match that isn't ours.
    CarWrapper find_car2() {
        ServerWrapper srv = server();
        CarWrapper local = gameWrapper->GetLocalCar();
        if (srv.IsNull()) return CarWrapper(0);
        ArrayWrapper<CarWrapper> cars = srv.GetCars();
        for (int i = 0; i < cars.Count(); ++i) {
            CarWrapper c = cars.Get(i);
            if (!c.IsNull() && (local.IsNull() || c.memory_address != local.memory_address)) return c;
        }
        return CarWrapper(0);
    }

    void remove_bot() {
        if (!spawned_bot_) return;
        spawned_bot_ = false;
        ServerWrapper srv = server();
        CarWrapper c2 = find_car2();
        if (srv.IsNull() || c2.IsNull()) return;
        AIControllerWrapper ai = c2.GetAIController();
        if (!ai.IsNull()) srv.RemovePlayer(ai);
    }

    ControllerInput car2_controls() const {
        ControllerInput in{};
        const Segment& s = test().car2_input;
        in.Throttle = s.throttle;
        in.Steer = s.steer;
        in.ActivateBoost = s.boost;
        in.HoldingBoost = s.boost;
        in.Handbrake = s.handbrake;
        return in;
    }

    void place_car2(CarWrapper& c2, bool with_vel) {
        const Body& b = test().car2 ? *test().car2 : Body{{-3600, 4700, 17}, {0, -90, 0}, {}, {}};
        c2.SetLocation(to_vec(b.pos));
        c2.SetRotation(to_rot(b.rot));
        c2.SetVelocity(to_vec(with_vel ? b.vel : V3{}));
        c2.SetAngularVelocity(to_vec(with_vel ? b.angvel : V3{}), false);
    }

    // Put free play's unlimited boost back after a `boost N` test.
    void restore_unlimited_boost() {
        if (unlimited_saved_ < 0) return;
        CarWrapper car = gameWrapper->GetLocalCar();
        if (!car.IsNull()) {
            BoostWrapper boost = car.GetBoostComponent();
            if (!boost.IsNull()) boost.SetUnlimitedBoostRefCount(unlimited_saved_);
        }
        unlimited_saved_ = -1;
    }

    void stop(const std::string& why) {
        restore_unlimited_boost();
        restore_camera();
        restore_input();
        remove_bot();
        phase_ = Phase::Idle;
        rows_.clear();
        phys_.clear();
        status(why);
    }

    const Test& test() const { return queue_[queue_pos_]; }

    void begin_test() {
        phase_ = Phase::Settle;
        phase_start_ = -1;  // set on the first tick
        seg_ = 0;
        seg_ticks_ = 0;
        ticks_ = 0;
        frames_ = 0;
        ballcam_retry_ticks_ = 0;
        rows_.clear();
        phys_.clear();
        mark_ = NAN;
        clear_events();
        probes_.clear();
        car2_wait_ = -1;
        if (test().car2 && find_car2().IsNull()) {
            ServerWrapper srv = server();
            if (!srv.IsNull()) {
                srv.SpawnBot(23, "RLCal2");  // 23: Octane
                spawned_bot_ = true;
            }
        }
        apply_camera_overrides();
        wall_start_ = std::chrono::steady_clock::now();
        status("running " + test().name + " " + std::to_string(queue_pos_ + 1) + "/" +
               std::to_string(queue_.size()) + " " + run_dir_.filename().string());
    }

    void finish_test() {
        write_csv();
        restore_unlimited_boost();
        ++queue_pos_;
        if (queue_pos_ < queue_.size()) {
            if (!test().car2) remove_bot();
            begin_test();
        } else {
            restore_camera();
            restore_input();
            remove_bot();
            phase_ = Phase::Idle;
            status("done " + run_dir_.filename().string());
        }
    }

    // Place car and ball. Velocities only when `with_vel` (at "go").
    void place(CarWrapper& car, BallWrapper& ball, bool with_vel) {
        const Test& t = test();
        car.SetLocation(to_vec(t.car.pos));
        car.SetRotation(to_rot(t.car.rot));
        car.SetVelocity(to_vec(with_vel ? t.car.vel : V3{}));
        car.SetAngularVelocity(to_vec(with_vel ? t.car.angvel : V3{}), false);
        if (!ball.IsNull()) {
            ball.SetLocation(to_vec(t.ball.pos));
            ball.SetVelocity(to_vec(with_vel ? t.ball.vel : V3{}));
            ball.SetAngularVelocity(to_vec(with_vel ? t.ball.angvel : V3{}), false);
        }
    }

    // The PRI's bUsingSecondaryCamera never changes here; the camera's state
    // name does.
    bool ballcam_on(CarWrapper&) {
        CameraWrapper cam = gameWrapper->GetCamera();
        return !cam.IsNull() && cam.GetCameraState() == "CameraState_BallCam_TA";
    }

    // Toggle ball cam toward `want`: press on one tick, release on the next,
    // then give the game a few ticks before checking again.
    void drive_ballcam(CarWrapper& car, bool want) {
        PlayerControllerWrapper pc = car.GetPlayerController();
        if (pc.IsNull()) return;
        if (ballcam_release_pending_) {
            pc.ReleaseSecondaryCamera();
            ballcam_release_pending_ = false;
            ballcam_retry_ticks_ = 12;
            return;
        }
        if (ballcam_retry_ticks_ > 0) { --ballcam_retry_ticks_; return; }
        if (ballcam_on(car) != want) {
            pc.PressSecondaryCamera();
            ballcam_release_pending_ = true;
        }
    }

    // A segment's `until` condition, from the state at the start of this tick.
    bool until_holds(const Segment& s, CarWrapper& car, BallWrapper& ball) {
        using U = Segment::Until;
        if (s.until == U::None) return false;
        if (s.until == U::OnGround) return car.IsOnGround();
        if (ball.IsNull()) return false;
        const Vector b = ball.GetLocation();
        if (s.until == U::BallBelow) return b.Z < s.until_value && ball.GetVelocity().Z < 0;
        const Vector c = car.GetLocation();
        const float dx = b.X - c.X, dy = b.Y - c.Y, dz = b.Z - c.Z;
        return std::sqrt(dx * dx + dy * dy + dz * dz) < s.until_value;
    }

    // Move to the segment this tick belongs to. Time-based segments end on
    // game time (once per rendered frame), tick-based ones on Run ticks, and
    // either one early once its `until` holds.
    void advance_segments(CarWrapper& car, BallWrapper& ball, float now) {
        const auto& segs = test().segments;
        while (seg_ < segs.size()) {
            const Segment& s = segs[seg_];
            if (until_holds(s, car, ball)) {
                seg_start_ = now;
            } else if (s.ticks > 0) {
                if (seg_ticks_ < s.ticks) break;
                seg_start_ = now;
            } else {
                if (now - seg_start_ < s.duration) break;
                seg_start_ += s.duration;
            }
            ++seg_;
            seg_ticks_ = 0;
            if (seg_ < segs.size()) apply_segment_start(car);
        }
    }

    void set_boost(CarWrapper& car, float amount_0_100) {
        BoostWrapper boost = car.GetBoostComponent();
        if (!boost.IsNull()) boost.SetCurrentBoostAmount(amount_0_100 / 100.0f);
    }

    // SetVehicleInput of a car that isn't ours (the second car): the test's
    // constant car2input while running, nothing otherwise.
    void on_other_input(CarWrapper& car, void* params) {
        auto* input = static_cast<ControllerInput*>(params);
        *input = (phase_ == Phase::Run && test().car2) ? car2_controls() : ControllerInput{};
        (void)car;
    }

    void on_input(CarWrapper car, void* params) {
        if (phase_ == Phase::Idle || car.IsNull() || !params) return;
        CarWrapper local = gameWrapper->GetLocalCar();
        if (local.IsNull()) return;
        if (car.memory_address != local.memory_address) { on_other_input(car, params); return; }
        ServerWrapper srv = server();
        if (srv.IsNull()) { stop("error: left freeplay"); return; }
        BallWrapper ball = srv.GetBall();

        auto* input = static_cast<ControllerInput*>(params);
        const float now = car.GetWorldInfo().GetTimeSeconds();
        ++ticks_;

        // Without `boost`, keep it full; with it, hold the start amount
        // during the settle and leave it to the game once running.
        if (!test().boost) set_boost(car, 100.0f);
        else if (phase_ == Phase::Settle) set_boost(car, *test().boost);
        apply_input_overrides(car);

        // The second car: held during the settle (and parked out of the way
        // in tests without one), its input set here too in case the bot's
        // own SetVehicleInput isn't hooked.
        CarWrapper car2 = find_car2();
        if (!car2.IsNull()) {
            BoostWrapper boost2 = car2.GetBoostComponent();  // always full, like ours by default
            if (!boost2.IsNull()) boost2.SetCurrentBoostAmount(1.0f);
            if (phase_ == Phase::Settle || !test().car2) place_car2(car2, false);
            car2.SetInput((phase_ == Phase::Run && test().car2) ? car2_controls() : ControllerInput{});
        }

        ControllerInput in{};
        if (phase_ == Phase::Settle) {
            if (phase_start_ < 0) phase_start_ = now;
            place(car, ball, false);
            drive_ballcam(car, test().ballcam);
            bool car2_ready = !test().car2 || !car2.IsNull();
            if (!car2_ready) {
                if (car2_wait_ < 0) car2_wait_ = now;
                if (now - car2_wait_ > 15.0f) { stop("error: no second car (SpawnBot failed?)"); return; }
            }
            if (now - phase_start_ >= test().settle && !ballcam_release_pending_ &&
                ballcam_on(car) == test().ballcam && car2_ready) {
                place(car, ball, true);
                if (test().car2) place_car2(car2, true);
                if (test().boost) {
                    BoostWrapper boost = car.GetBoostComponent();
                    if (!boost.IsNull()) {
                        if (unlimited_saved_ < 0) unlimited_saved_ = boost.GetUnlimitedBoostRefCount();
                        boost.SetUnlimitedBoostRefCount(0);  // free play's unlimited boost off
                    }
                    set_boost(car, *test().boost);
                    srv.ResetPickups();  // every pad available at go
                }
                // Teleporting keeps the jump state of the previous test (a car
                // placed in the air would start with bJumped from it and its
                // flip long expired), so every test starts from clean flags
                // unless `carflags` asks for them.
                car.SetbJumped(test().flag_jumped ? 1 : 0);
                car.SetbDoubleJumped(test().flag_double_jumped ? 1 : 0);
                clear_events();
                phase_ = Phase::Run;
                phase_start_ = now;
                seg_ = 0;
                seg_ticks_ = 0;
                seg_start_ = now;
                apply_segment_start(car);
            }
        } else {
            advance_segments(car, ball, now);
            if (seg_ >= test().segments.size()) {
                *input = ControllerInput{};
                last_input_ = *input;
                finish_test();
                return;
            }
            ++seg_ticks_;
            const Segment& s = test().segments[seg_];
            if (s.ballcam) drive_ballcam(car, *s.ballcam);
            if (s.manual) {  // keep and record what the game produced
                last_input_ = *input;
                log_physics(car, ball, *input);
                return;
            }
            in.Throttle = s.throttle;
            in.Steer = s.steer;
            in.Pitch = s.pitch;
            in.Yaw = s.yaw;
            in.Roll = s.roll;
            // A dodge's direction comes from these, not from pitch/yaw, when
            // the input is overridden. Stick forward (pitch -1) = front flip.
            in.DodgeForward = -s.pitch;
            in.DodgeStrafe = s.yaw;
            in.Handbrake = s.handbrake;
            in.Jump = s.jump;
            in.ActivateBoost = s.boost;
            in.HoldingBoost = s.boost;
            if (s.aim || s.aim_ball) {
                V3 target = s.aim ? *s.aim : V3{};
                if (s.aim_ball && !ball.IsNull()) {
                    Vector b = ball.GetLocation();
                    target = {b.X, b.Y, b.Z};
                }
                Vector p = car.GetLocation();
                V3 d{target.x - p.X, target.y - p.Y, target.z - p.Z};
                V3 f, r, u;
                rot_axes(car.GetRotation(), f, r, u);
                const float angle = std::atan2(dot(d, r), dot(d, f));
                in.Steer = std::clamp(angle * s.aim_gain, -1.0f, 1.0f);
            }
        }
        *input = in;
        last_input_ = in;
        if (phase_ == Phase::Run) log_physics(car, ball, in);
    }

    static constexpr const char* kPhysHeader =
        "tick,t_s,seg,rb_time,"
        "x,y,z,qx,qy,qz,qw,vx,vy,vz,avx,avy,avz,"
        "bx,by,bz,bvx,bvy,bvz,bavx,bavy,bavz,"
        "throttle,steer,pitch,yaw,roll,dodge_fwd,dodge_strafe,jump,boost,handbrake,"
        "on_ground,wheels,jumped,double_jumped,supersonic,boost_amount,"
        "vs_throttle,vs_steer,vs_brake,vs_handbrake";

    // One row per physics tick, read in SetVehicleInput: the car and ball as
    // the hook sees them and the input this tick is given. Full float
    // precision from the rigid-body state; per-wheel contact, suspension,
    // spin and steer angle follow.
    void log_physics(CarWrapper& car, BallWrapper& ball, const ControllerInput& in) {
        char b[1024];
        RBState r = car.GetRBState();
        RBState br{};
        if (!ball.IsNull()) br = ball.GetRBState();
        const float now = car.GetWorldInfo().GetTimeSeconds();
        BoostWrapper boost = car.GetBoostComponent();
        VehicleSimWrapper vs = car.GetVehicleSim();
        std::snprintf(b, sizeof b,
            "%ld,%.6f,%d,%.6f,"
            "%.4f,%.4f,%.4f,%.7f,%.7f,%.7f,%.7f,%.4f,%.4f,%.4f,%.6f,%.6f,%.6f,"
            "%.4f,%.4f,%.4f,%.4f,%.4f,%.4f,%.6f,%.6f,%.6f,"
            "%.5f,%.5f,%.5f,%.5f,%.5f,%.5f,%.5f,%d,%d,%d,"
            "%d,%d,%d,%d,%d,%.4f,"
            "%.5f,%.5f,%.5f,%.5f",
            ticks_, now - phase_start_, static_cast<int>(seg_), r.Time,
            r.Location.X, r.Location.Y, r.Location.Z, r.Quaternion.X, r.Quaternion.Y, r.Quaternion.Z,
            r.Quaternion.W, r.LinearVelocity.X, r.LinearVelocity.Y, r.LinearVelocity.Z,
            r.AngularVelocity.X, r.AngularVelocity.Y, r.AngularVelocity.Z,
            br.Location.X, br.Location.Y, br.Location.Z, br.LinearVelocity.X, br.LinearVelocity.Y,
            br.LinearVelocity.Z, br.AngularVelocity.X, br.AngularVelocity.Y, br.AngularVelocity.Z,
            in.Throttle, in.Steer, in.Pitch, in.Yaw, in.Roll, in.DodgeForward, in.DodgeStrafe,
            static_cast<int>(in.Jump), static_cast<int>(in.ActivateBoost), static_cast<int>(in.Handbrake),
            car.IsOnGround() ? 1 : 0, car.GetNumWheelWorldContacts(), car.GetbJumped() ? 1 : 0,
            car.GetbDoubleJumped() ? 1 : 0, car.GetbSuperSonic() ? 1 : 0,
            boost.IsNull() ? -1.0f : boost.GetCurrentBoostAmount(),
            vs.IsNull() ? NAN : vs.GetOutputThrottle(), vs.IsNull() ? NAN : vs.GetOutputSteer(),
            vs.IsNull() ? NAN : vs.GetOutputBrake(), vs.IsNull() ? NAN : vs.GetOutputHandbrake());
        std::string line(b);
        // Which wheels' contact is the ball (the contact's Actor) or world
        // geometry (bHasContactWithWorldGeometry): bit i = wheel i.
        int wheel_ball_mask = 0, wheel_world_mask = 0;
        const uintptr_t ball_addr = ball.IsNull() ? 0 : ball.memory_address;
        {
            // Always 4 wheel groups so the columns stay aligned with the header.
            ArrayWrapper<WheelWrapper> wheels = vs.IsNull() ? ArrayWrapper<WheelWrapper>(0) : vs.GetWheels();
            const int nw = vs.IsNull() ? 0 : wheels.Count();
            for (int i = 0; i < 4; ++i) {
                if (i >= nw) { line += ",nan,nan,nan,nan,nan,nan"; continue; }
                WheelWrapper w = wheels.Get(i);
                WheelContactData c = w.GetContact();
                if (c.bHasContact && ball_addr && reinterpret_cast<uintptr_t>(c.Actor) == ball_addr)
                    wheel_ball_mask |= 1 << i;
                if (c.bHasContact && c.bHasContactWithWorldGeometry) wheel_world_mask |= 1 << i;
                std::snprintf(b, sizeof b, ",%d,%.4f,%.4f,%.5f,%.5f,%.4f", c.bHasContact ? 1 : 0,
                              w.GetSuspensionDistance(), w.GetSpinSpeed(), w.GetSteer2(),
                              w.GetFrictionCurveInput(), c.Normal.Z);
                line += b;
            }
        }
        std::snprintf(b, sizeof b, ",%d,%.3f,%.3f,%.3f,%.5f,%.5f,%.5f,%d,%d", hits_, hit_loc_.X, hit_loc_.Y,
                      hit_loc_.Z, hit_normal_.X, hit_normal_.Y, hit_normal_.Z, touches_, touch_type_);
        line += b;
        line += flip_state(car);
        std::snprintf(b, sizeof b, ",%d,%.1f,%.1f,%.1f,%d,%d,%d,%.3f,%.3f,%.3f,%.5f,%.5f,%.5f", pads_, pad_loc_.X,
                      pad_loc_.Y, pad_loc_.Z, pad_picked_, bumps_, bump_car_, bump_loc_.X, bump_loc_.Y, bump_loc_.Z,
                      bump_normal_.X, bump_normal_.Y, bump_normal_.Z);
        line += b;
        int wheel_ball_n = 0;
        for (int i = 0; i < 4; ++i) wheel_ball_n += (wheel_ball_mask >> i) & 1;
        std::snprintf(b, sizeof b, ",%d,%d,%d", wheel_ball_n, wheel_ball_mask, wheel_world_mask);
        line += b;
        std::snprintf(b, sizeof b, ",%d,%d,%.5f,%.5f,%.5f", goals_, bworld_, bworld_normal_.X, bworld_normal_.Y,
                      bworld_normal_.Z);
        line += b;
        if (test().car2) line += car2_columns();
        clear_events();
        phys_ += line + "\n";
    }

    // Columns after the touch columns (kExtraHeader). Jump/flip state: the
    // game's own HasFlip, the components' active flags and timers (CarComponent
    // GetActiveTime/GetInactiveTime), time off the ground and below supersonic.
    static constexpr const char* kExtraHeader =
        ",has_flip,can_jump,on_wall,dodging,jump_active,jump_t,jump_idle_t,djump_active,djump_t,"
        "dodge_active,dodge_t,dodge_idle_t,time_off_ground,time_below_ss"
        ",pad_n,pad_x,pad_y,pad_z,pad_picked,bump_n,bump_car,bump_x,bump_y,bump_z,bump_nx,bump_ny,bump_nz"
        ",wball_n,wball_mask,wworld_mask,goal_n,bworld_n,bworld_nx,bworld_ny,bworld_nz";
    static constexpr const char* kCar2Header =
        ",c2_valid,c2_x,c2_y,c2_z,c2_qx,c2_qy,c2_qz,c2_qw,c2_vx,c2_vy,c2_vz,c2_avx,c2_avy,c2_avz"
        ",c2_on_ground,c2_wheels,c2_throttle,c2_steer,c2_boost,c2_handbrake,c2_supersonic"
        ",c2_hit_n,c2_hit_x,c2_hit_y,c2_hit_z,c2_hit_nx,c2_hit_ny,c2_hit_nz,touch_car";

    std::string flip_state(CarWrapper& car) {
        char b[512];
        JumpComponentWrapper j = car.GetJumpComponent();
        DoubleJumpComponentWrapper dj = car.GetDoubleJumpComponent();
        DodgeComponentWrapper d = car.GetDodgeComponent();
        auto active = [](CarComponentWrapper c) { return c.IsNull() ? -1 : (c.GetbActive() ? 1 : 0); };
        auto t_on = [](CarComponentWrapper c) { return c.IsNull() ? NAN : c.GetActiveTime(); };
        auto t_off = [](CarComponentWrapper c) { return c.IsNull() ? NAN : c.GetInactiveTime(); };
        std::snprintf(b, sizeof b, ",%d,%d,%d,%d,%d,%.5f,%.5f,%d,%.5f,%d,%.5f,%.5f,%.5f,%.5f",
                      car.HasFlip() ? 1 : 0, car.GetbCanJump() ? 1 : 0, car.IsOnWall() ? 1 : 0,
                      car.IsDodging() ? 1 : 0, active(j), t_on(j), t_off(j), active(dj), t_on(dj), active(d),
                      t_on(d), t_off(d), car.GetTimeOffGround(), car.GetTimeBelowSupersonicSpeed());
        return b;
    }

    std::string car2_columns() {
        char b[256];
        // The second car's ball hits and who touched (events since the last row).
        std::snprintf(b, sizeof b, ",%d,%.3f,%.3f,%.3f,%.5f,%.5f,%.5f,%d", c2_hits_, c2_hit_loc_.X, c2_hit_loc_.Y,
                      c2_hit_loc_.Z, c2_hit_normal_.X, c2_hit_normal_.Y, c2_hit_normal_.Z, touch_car_);
        return car2_state_columns() + b;
    }

    std::string car2_state_columns() {
        char b[512];
        CarWrapper c2 = find_car2();
        if (c2.IsNull()) {  // e.g. demolished
            std::string row = ",0";
            for (int i = 0; i < 20; ++i) row += ",nan";
            return row;
        }
        RBState r = c2.GetRBState();
        const ControllerInput in = car2_controls();
        std::snprintf(b, sizeof b,
                      ",1,%.4f,%.4f,%.4f,%.7f,%.7f,%.7f,%.7f,%.4f,%.4f,%.4f,%.6f,%.6f,%.6f,%d,%d,%.5f,%.5f,%d,%d,%d",
                      r.Location.X, r.Location.Y, r.Location.Z, r.Quaternion.X, r.Quaternion.Y, r.Quaternion.Z,
                      r.Quaternion.W, r.LinearVelocity.X, r.LinearVelocity.Y, r.LinearVelocity.Z,
                      r.AngularVelocity.X, r.AngularVelocity.Y, r.AngularVelocity.Z, c2.IsOnGround() ? 1 : 0,
                      c2.GetNumWheelWorldContacts(), in.Throttle, in.Steer, static_cast<int>(in.ActivateBoost),
                      static_cast<int>(in.Handbrake), c2.GetbSuperSonic() ? 1 : 0);
        return b;
    }

    // Car_TA.OnHitBall(Ball_TA Ball, Vector HitLocation, Vector HitNormal).
    struct HitBallParams {
        uintptr_t ball;
        Vector location;
        Vector normal;
    };
    // Ball_TA.OnCarTouch(Car_TA HitCar, byte HitType).
    struct CarTouchParams {
        uintptr_t car;
        uint8_t hit_type;
    };
    int hits_ = 0;
    Vector hit_loc_{NAN, NAN, NAN}, hit_normal_{NAN, NAN, NAN};
    int touches_ = 0;
    int touch_type_ = -1;

    // The second car's OnHitBall calls (c2_hit_*, two-car tests only) and
    // which cars OnCarTouch named since the previous row (touch_car: bit 0
    // ours, bit 1 another car).
    int c2_hits_ = 0;
    Vector c2_hit_loc_{NAN, NAN, NAN}, c2_hit_normal_{NAN, NAN, NAN};
    int touch_car_ = 0;

    void on_hit_ball(CarWrapper car, void* params) {
        if (phase_ != Phase::Run || car.IsNull() || !params) return;
        CarWrapper local = gameWrapper->GetLocalCar();
        if (local.IsNull()) return;
        const auto* p = static_cast<const HitBallParams*>(params);
        if (car.memory_address != local.memory_address) {
            ++c2_hits_;
            c2_hit_loc_ = p->location;
            c2_hit_normal_ = p->normal;
            return;
        }
        ++hits_;
        hit_loc_ = p->location;
        hit_normal_ = p->normal;
    }

    void on_car_touch(void* params) {
        if (phase_ != Phase::Run || !params) return;
        const auto* p = static_cast<const CarTouchParams*>(params);
        ++touches_;
        touch_type_ = p->hit_type;
        CarWrapper local = gameWrapper->GetLocalCar();
        if (!local.IsNull() && p->car) touch_car_ |= p->car == local.memory_address ? 1 : 2;
    }

    // VehiclePickup_TA.SetPickedUp, after the call: a pad picked up (1) or
    // respawned (0). Any car's pickups count.
    int pads_ = 0;
    Vector pad_loc_{NAN, NAN, NAN};
    int pad_picked_ = -1;
    // picked: 1 from OnPickUp, 0 from OnSpawn (bPickedUp still reads 0 after
    // OnPickUp, so the hook says which it was).
    void on_pickup(ActorWrapper pad, int picked) {
        if (phase_ != Phase::Run || pad.IsNull()) return;
        ++pads_;
        pad_loc_ = pad.GetLocation();
        pad_picked_ = picked;
    }

    // Car_TA.BumpCar(float Speed, Car_TA OtherCar, Vector HitLocation, Vector HitNormal),
    // called on the car that bumps; bump_car says which (1 ours, 2 the other).
    struct BumpCarParams {
        float speed;
        uintptr_t other;
        Vector location;
        Vector normal;
    };
    int bumps_ = 0, bump_car_ = 0;
    Vector bump_loc_{NAN, NAN, NAN}, bump_normal_{NAN, NAN, NAN};
    bool is_local(CarWrapper& car) {
        CarWrapper local = gameWrapper->GetLocalCar();
        return !local.IsNull() && car.memory_address == local.memory_address;
    }
    void on_car_impact(CarWrapper car, void* params) {
        if (phase_ != Phase::Run || car.IsNull() || !params) return;
        const auto* p = static_cast<const BumpCarParams*>(params);
        ++bumps_;
        bump_car_ = is_local(car) ? 1 : 2;
        bump_loc_ = p->location;
        bump_normal_ = p->normal;
    }
    // Car_TA.Demolish(Attacker, ...), called on the victim: bump_car -1 ours
    // demolished, -2 the other; no location.
    void on_demolish(CarWrapper car) {
        if (phase_ != Phase::Run || car.IsNull()) return;
        ++bumps_;
        bump_car_ = is_local(car) ? -1 : -2;
        bump_loc_ = bump_normal_ = Vector{NAN, NAN, NAN};
    }

    // Ball_TA.OnHitGoal(Goal_TA Goal, Vector HitLoc): the ball crossed a goal
    // line. Ball_TA.EventHitWorld(Ball_TA Ball, Vector HitLocation, Vector
    // HitNormal): the ball touched world geometry; bworld_n* is the normal.
    int goals_ = 0, bworld_ = 0;
    Vector bworld_normal_{NAN, NAN, NAN};
    void on_ball_world(void* params) {
        if (phase_ != Phase::Run) return;
        ++bworld_;
        if (params) bworld_normal_ = static_cast<const HitBallParams*>(params)->normal;  // object, Vector, Vector
    }

    void clear_touches() {
        hits_ = 0;
        touches_ = 0;
        touch_type_ = -1;
        hit_loc_ = hit_normal_ = Vector{NAN, NAN, NAN};
        c2_hits_ = 0;
        c2_hit_loc_ = c2_hit_normal_ = Vector{NAN, NAN, NAN};
        touch_car_ = 0;
    }

    static constexpr const char* kProbes[] = {
        "Function TAGame.Car_TA.EventHitCar",          // any car-car contact, on both cars
        "Function TAGame.Car_TA.OnRigidBodyCollision",
        "Function TAGame.VehiclePickup_TA.EventPickedUp",
    };
    std::map<std::string, std::pair<int, long>> probes_;  // name -> (calls, first tick)

    void clear_events() {
        clear_touches();
        pads_ = 0;
        pad_picked_ = -1;
        pad_loc_ = Vector{NAN, NAN, NAN};
        bumps_ = 0;
        bump_car_ = 0;
        bump_loc_ = bump_normal_ = Vector{NAN, NAN, NAN};
        goals_ = bworld_ = 0;
        bworld_normal_ = Vector{NAN, NAN, NAN};
    }

    void apply_segment_start(CarWrapper& car) {
        ballcam_retry_ticks_ = 0;
        const auto& segs = test().segments;
        if (seg_ < segs.size() && segs[seg_].setboost) set_boost(car, *segs[seg_].setboost);
    }

    void on_frame(CanvasWrapper canvas) {
        if (phase_ == Phase::Idle) return;
        CarWrapper car = gameWrapper->GetLocalCar();
        CameraWrapper cam = gameWrapper->GetCamera();
        ServerWrapper srv = server();
        if (car.IsNull() || cam.IsNull() || srv.IsNull()) return;
        BallWrapper ball = srv.GetBall();

        canvas.SetColor(255, 255, 0, 255);
        canvas.SetPosition(Vector2F{40, 40});
        canvas.DrawString("RLCal " + std::string(phase_ == Phase::Settle ? "settle " : "REC ") +
                          test().name, 2.0f, 2.0f);
        // A kickoff-style countdown, so a player driving a `manual` test can
        // time "go" as in a real kickoff (3, 2, 1, then GO with the recording).
        if (phase_ == Phase::Settle && phase_start_ >= 0) {
            const float left = test().settle - (car.GetWorldInfo().GetTimeSeconds() - phase_start_);
            canvas.SetPosition(Vector2F{40, 90});
            canvas.DrawString(std::to_string(std::max(1, static_cast<int>(std::ceil(left)))), 6.0f, 6.0f);
        } else if (phase_ == Phase::Run && car.GetWorldInfo().GetTimeSeconds() - phase_start_ < 0.5f) {
            canvas.SetPosition(Vector2F{40, 90});
            canvas.DrawString("GO", 6.0f, 6.0f);
        }

        if (frames_ == 0) header(cam, canvas, car);
        ++frames_;

        const double wall = std::chrono::duration<double>(std::chrono::steady_clock::now() - wall_start_).count();
        const float now = car.GetWorldInfo().GetTimeSeconds();
        POV pov = cam.GetPOV();
        Rotator swivel = cam.GetCurrentSwivel();
        Vector cl = car.GetLocation(), cv = car.GetVelocity(), cav = car.GetAngularVelocity();
        Rotator cr = car.GetRotation();
        Vector bl, bv;
        if (!ball.IsNull()) { bl = ball.GetLocation(); bv = ball.GetVelocity(); }
        const ControllerInput& in = last_input_;

        char buf[1024];
        std::snprintf(buf, sizeof buf,
            "%ld,%.6f,%.6f,%ld,%d,%d,"
            "%.3f,%.3f,%.3f,%d,%d,%d,%.4f,%d,%d,%d,%s,"
            "%.3f,%.3f,%.3f,%d,%d,%d,%.3f,%.3f,%.3f,%.5f,%.5f,%.5f,%d,%d,%d,"
            "%.3f,%.3f,%.3f,%.3f,%.3f,%.3f,"
            "%.3f,%.3f,%.3f,%.3f,%.3f,%d,%d,%d\n",
            frames_, wall, now - phase_start_, ticks_, phase_ == Phase::Run ? 1 : 0, static_cast<int>(seg_),
            pov.location.X, pov.location.Y, pov.location.Z,
            pov.rotation.Pitch, pov.rotation.Yaw, pov.rotation.Roll, pov.FOV,
            swivel.Pitch, swivel.Yaw, ballcam_on(car) ? 1 : 0, cam.GetCameraState().c_str(),
            cl.X, cl.Y, cl.Z, cr.Pitch, cr.Yaw, cr.Roll, cv.X, cv.Y, cv.Z, cav.X, cav.Y, cav.Z,
            car.GetNumWheelWorldContacts(), car.IsOnGround() ? 1 : 0, car.IsOnWall() ? 1 : 0,
            bl.X, bl.Y, bl.Z, bv.X, bv.Y, bv.Z,
            in.Throttle, in.Steer, in.Pitch, in.Yaw, in.Roll,
            static_cast<int>(in.ActivateBoost), static_cast<int>(in.Jump), static_cast<int>(in.Handbrake));
        std::string line(buf);
        line.pop_back();  // newline
        rows_ += line + internals(car, cam) + "\n";
    }

    // Metadata as '#' comment lines, then the column header.
    std::string input_header(CarWrapper& car) {
        apply_input_overrides(car);  // so the header shows what this test runs with
        std::ostringstream h;
        h << "# input";
        for (const auto& [k, a] : input_setting_addrs(car)) h << " " << k << "=" << read_f(a);
        h << " deadzones=" << gamepad_deadzones() << "\n";
        return h.str();
    }

    void header(CameraWrapper& cam, CanvasWrapper& canvas, CarWrapper& car) {
        ProfileCameraSettings s = cam.GetCameraSettings();
        Vector2 size = canvas.GetSize();
        std::ostringstream h;
        h << "# test=" << test().name << "\n"
          << "# camera fov=" << s.FOV << " height=" << s.Height << " pitch=" << s.Pitch
          << " distance=" << s.Distance << " stiffness=" << s.Stiffness
          << " swivel_speed=" << s.SwivelSpeed << " transition_speed=" << s.TransitionSpeed << "\n"
          << "# swivel_fast_speed=" << cam.GetSwivelFastSpeed() << " swivel_die_rate=" << cam.GetSwivelDieRate() << "\n"
          << "# screen=" << size.X << "x" << size.Y << "\n"
          << input_header(car)
          << chassis_spring_header(car)
          << "# rotations are Unreal units (65536 per turn); positions uu; car angvel rad/s\n"
          << "frame,wall_s,t_s,tick,running,seg,"
             "cam_x,cam_y,cam_z,cam_pitch,cam_yaw,cam_roll,cam_fov,swivel_pitch,swivel_yaw,ballcam,cam_state,"
             "car_x,car_y,car_z,car_pitch,car_yaw,car_roll,car_vx,car_vy,car_vz,car_avx,car_avy,car_avz,"
             "wheels,on_ground,on_wall,"
             "ball_x,ball_y,ball_z,ball_vx,ball_vy,ball_vz,"
             "in_throttle,in_steer,in_pitch,in_yaw,in_roll,in_boost,in_jump,in_handbrake"
          << kInternalsHeader << "\n";
        rows_ = h.str() + rows_;
    }

    static void hitbox_line(std::ostream& out, CarWrapper& c, int which) {
        if (c.IsNull()) return;
        const Vector e = c.GetLocalCollisionExtent(), o = c.GetLocalCollisionOffset();
        out << "# hitbox car=" << which << " extent=" << e.X << "," << e.Y << "," << e.Z << " offset=" << o.X << ","
            << o.Y << "," << o.Z << " scale=" << c.GetReplicatedCarScale() << "\n";
    }

    void write_csv() {
        std::ofstream out(run_dir_ / (test().name + ".csv"), std::ios::trunc);
        out << rows_;
        rows_.clear();
        std::ofstream ph(run_dir_ / (test().name + ".phys.csv"), std::ios::trunc);
        CarWrapper car = gameWrapper->GetLocalCar();
        ph << "# test=" << test().name << "\n";
        if (!car.IsNull()) {
            ph << "# body=" << car.GetLoadoutBody() << " team=" << static_cast<int>(car.GetTeamNum2())
               << " max_time_for_dodge=" << car.GetMaxTimeForDodge() << "\n";
        }
        if (test().boost) {
            ph << "# boost=tracked start=" << *test().boost << " (pads reset at go)"
               << " unlimited_refcount_was=" << unlimited_saved_ << "\n";
        }
        else ph << "# boost=refilled every tick\n";
        if (test().car2) {
            CarWrapper c2 = find_car2();
            ph << "# car2 body=" << (c2.IsNull() ? -1 : c2.GetLoadoutBody())
               << " team=" << (c2.IsNull() ? -1 : static_cast<int>(c2.GetTeamNum2())) << "\n";
            // The bot's hitbox isn't always the Octane's whatever its body says
            // (Dominus- and Hybrid-sized in two runs): both cars' collision box
            // as the game reports it (a little larger than the simulated one).
            hitbox_line(ph, car, 1);
            hitbox_line(ph, c2, 2);
        }
        for (const auto& [name, pr] : probes_)
            ph << "# probe " << name << " calls=" << pr.first << " first_tick=" << pr.second << "\n";
        ph << "# state as read in SetVehicleInput, before this tick's input; quaternion is the rigid body's\n"
           << "# hit_*: Car_TA.OnHitBall calls (count, last location and normal) and touch_*: Ball_TA.OnCarTouch\n"
           << "# calls (count, last HitType) since the previous row, i.e. during the tick that led to this state\n"
           << "# pad_*: VehiclePickup_TA.OnPickUp/OnSpawn calls (count, last pad location, 1 picked up, 0 respawned) and\n"
           << "# bump_*: Car_TA.BumpCar calls (count, bumping car 1 ours 2 other, last location and normal;\n"
           << "# Car_TA.Demolish on the victim counts too, bump_car -1 ours -2 other, no location)\n"
           << "# since the previous row; boost_amount is 0-1\n"
           << "# wball_n/wball_mask: wheels whose contact is the ball (bit i = wheel i, as w<i>_*);\n"
           << "# wworld_mask: wheels touching world geometry\n"
           << kPhysHeader;
        for (int i = 0; i < 4; ++i)
            ph << ",w" << i << "_contact,w" << i << "_susp,w" << i << "_spin,w" << i << "_steer,w" << i
               << "_fric,w" << i << "_nz";
        ph << ",hit_n,hit_x,hit_y,hit_z,hit_nx,hit_ny,hit_nz,touch_n,touch_type" << kExtraHeader
           << (test().car2 ? kCar2Header : "") << "\n" << phys_;
        phys_.clear();
    }
};

BAKKESMOD_PLUGIN(RLCal, "RLCal calibration recorder", "0.2", PLUGINTYPE_FREEPLAY)
