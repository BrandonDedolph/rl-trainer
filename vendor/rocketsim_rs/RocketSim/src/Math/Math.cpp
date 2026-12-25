#include "Math.h"

RS_NS_START

float LinearPieceCurve::GetOutput(float input, float defaultOutput) const {
	float output = input;

	if (!valueMappings.empty()) {

		// Make sure it isnt before/at the first value mapping
		auto& firstValPair = *valueMappings.begin();
		if (input <= firstValPair.first)
			return firstValPair.second;

		for (auto itr = std::next(valueMappings.begin()); itr != valueMappings.end(); itr++) {
			if (itr->first > input) {
				// Found the point bigger than it! Get surrounding
				auto& afterPair = *itr;
				auto& beforePair = *std::prev(itr);

				float rangeBetween = afterPair.first - beforePair.first;
				float valDiffBetween = afterPair.second - beforePair.second;
				float linearInterpFactor = (input - beforePair.first) / rangeBetween;
				return beforePair.second + valDiffBetween * linearInterpFactor;
			}
		}

		// Must be beyond the largest input mapping, return that
		return std::prev(valueMappings.end())->second;
	} else {
		return defaultOutput;
	}

	return output;
}

// RLCAL PATCH (rl-trainer, see vendor/PATCHES.md #63)
void Math::QuantizeBodyState(btRigidBody& body) {
	// Cut toward zero to a whole number of steps, then a tenth of a step out
	// (so that cutting it again gives the same number). Less than a step is 0.
	auto cut = [](float val, double stepsPerUnit) -> float {
		double steps = floor(fabs((double)val) * stepsPerUnit);
		return steps > 0 ? (float)copysign((steps + 0.1) / stepsPerUnit, (double)val) : 0;
	};

	btVector3 pos = body.getWorldTransform().getOrigin(), vel = body.getLinearVelocity(), angVel = body.getAngularVelocity();
	for (int i = 0; i < 3; i++) {
		pos[i] = (float)(round((double)pos[i] * BT_TO_UU * 100) / 100 / BT_TO_UU); // 0.01 uu
		vel[i] = cut(vel[i], 100.0 * BT_TO_UU); // 0.01 uu/s
		angVel[i] = cut(angVel[i], 10000.0); // 0.0001 rad/s
	}
	body.getWorldTransform().setOrigin(pos);
	body.setLinearVelocity(vel);
	body.setAngularVelocity(angVel);
}

btVector3 Math::RoundVec(btVector3 vec, float precision) {
	vec.x() = roundf(vec.x() / precision) * precision;
	vec.y() = roundf(vec.y() / precision) * precision;
	vec.z() = roundf(vec.z() / precision) * precision;
	return vec;
}

int Math::RandInt(int min, int max, int seed) {
	if (seed != -1) {
		std::default_random_engine tempEngine = std::default_random_engine(seed);
		return min + (tempEngine() % (max - min));
	} else {
		std::default_random_engine& randEngine = GetRandEngine();
		return min + (randEngine() % (max - min));
	}
}

float Math::RandFloat(float min, float max) {
	std::default_random_engine& randEngine = GetRandEngine();
	return min + ((randEngine() / (float)randEngine.max()) * (max - min));
}

std::default_random_engine& Math::GetRandEngine() {
	static thread_local auto hashThreadID = std::hash<std::thread::id>();
	static thread_local uint64_t seed = RS_CUR_MS() + hashThreadID(std::this_thread::get_id());
	static thread_local std::default_random_engine randEngine = std::default_random_engine(seed);
	return randEngine;
}

float Math::WrapNormalizeFloat(float val, float minmax) {
	float result = fmod(val, minmax * 2);
	if (result > minmax)
		result -= minmax * 2;
	else if (result < -minmax)
		result += minmax * 2;
	return result;
}

Angle Math::RoundAngleUE3(Angle ang) {
	// See: https://unrealarchive.org/wikis/unreal-wiki/Rotator.html
	// You can determine the rounding from measuring the resulting vector directions from conversions
	// This was very, very annoying to figure out :/

	constexpr float TO_INTS = (float)(1 << 15) / M_PI;
	constexpr float BACK_TO_RADIANS = (1.f / TO_INTS) * 4.f;
	constexpr int ROUNDING_MASK = 0x4000 - 1;

	int rYaw = ((int)(ang.yaw * TO_INTS) >> 2) & ROUNDING_MASK;
	int rPitch = ((int)(ang.pitch * TO_INTS) >> 2) & ROUNDING_MASK;
	ang.yaw = rYaw * BACK_TO_RADIANS;
	ang.pitch = rPitch * BACK_TO_RADIANS;
	assert(ang.roll == 0);
	
	return ang;
}

RS_NS_END