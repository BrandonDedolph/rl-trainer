// RLCal: BakkesMod plugin for the calibration track (brief §12).
// C0: proves a plugin built on Linux (clang-cl + xwin) loads in the game.
#include "bakkesmod/plugin/bakkesmodplugin.h"

#include <string>
#include <vector>

class RLCal final : public BakkesMod::Plugin::BakkesModPlugin {
public:
    void onLoad() override {
        cvarManager->log("RLCal loaded (built on Linux with clang-cl)");
        cvarManager->registerNotifier(
            "rlcal_ping",
            [this](std::vector<std::string>) { cvarManager->log("rlcal: pong"); },
            "Check that RLCal is loaded", PERMISSION_ALL);
    }

    void onUnload() override {}
};

BAKKESMOD_PLUGIN(RLCal, "RLCal calibration recorder", "0.1", PLUGINTYPE_FREEPLAY)
