#include "BoostPad.h"

#include "../../RLConst.h"

#include "../../../libsrc/bullet3-3.24/BulletDynamics/Dynamics/btRigidBody.h"

RS_NS_START

void BoostPadConfig::Serialize(DataStreamOut& out) const {
	out.WriteMultiple(
		BOOSTPADCONFIG_SERIALIZATION_FIELDS
	);
}

void BoostPadConfig::Deserialize(DataStreamIn& in) {
	in.ReadMultiple(
		BOOSTPADCONFIG_SERIALIZATION_FIELDS
	);
}

void BoostPadState::Serialize(DataStreamOut& out) const {
	out.WriteMultiple(
		BOOSTPAD_SERIALIZATION_FIELDS
	);
}

void BoostPadState::Deserialize(DataStreamIn& in) {
	in.ReadMultiple(
		BOOSTPAD_SERIALIZATION_FIELDS
	);
}

BoostPad* BoostPad::_AllocBoostPad() {
	return new BoostPad();
}

void BoostPad::_Setup(const BoostPadConfig& config) {
	this->config = config;

	this->_posBT = config.pos * UU_TO_BT;

	{
		using namespace RLConst::BoostPads;

		float boxRad = (config.isBig ? BOX_RAD_BIG : BOX_RAD_SMALL) * UU_TO_BT;
		this->_boxMinBT = this->_posBT - Vec(boxRad, boxRad, 0);
		this->_boxMaxBT = this->_posBT + Vec(boxRad, boxRad, BOX_HEIGHT * UU_TO_BT);
	}
}

void BoostPad::_PreTickUpdate(float tickTime) {

	if (_internalState.cooldown > 0) {
		_internalState.cooldown = RS_MAX(_internalState.cooldown - tickTime, 0);
		// RLCAL PATCH (rl-trainer, see vendor/PATCHES.md #47): 1200 float
		// subtractions of 1/120 leave ~1e-5 of a 10 s cooldown, so a big pad
		// came back a tick late (1201 ticks); the game's is 10 s.
		if (_internalState.cooldown < tickTime * 0.01f)
			_internalState.cooldown = 0;
	}

	_internalState.isActive = (_internalState.cooldown == 0);

	_internalState.curLockedCar = NULL;
}

void BoostPad::_CheckCollide(Car* car) {
	using namespace RLConst::BoostPads;

	// RLCAL PATCH (rl-trainer, see vendor/PATCHES.md #47): Rocket League
	// picks a pad up when the car's actor Location is inside the pad's
	// cylinder. That Location is the rendered one, interpolated one tick
	// behind the rigid body, so the point tested lies between this tick's
	// start and end positions (the game's frame clock decides where; here
	// halfway). The same cylinder holds for a car already on the pad: stock
	// RocketSim switched to an AABB-box test for the car that touched it on
	// the previous tick, which the game doesn't have.
	Vec carPosEndBT = car->_rigidBody.getWorldTransform().m_origin;
	Vec carPosStartBT = car->_tickStartPos * UU_TO_BT;
	Vec carPosBT = carPosStartBT + (carPosEndBT - carPosStartBT) * PICKUP_TICK_FRACTION;

	bool colliding = false;
	float rad = (config.isBig ? CYL_RAD_BIG : CYL_RAD_SMALL) * UU_TO_BT;
	if (carPosBT.DistSq2D(this->_posBT) < (rad * rad))
		colliding = abs(carPosBT.z - this->_posBT.z) < (CYL_HEIGHT * UU_TO_BT);

	if (colliding)
		_internalState.curLockedCar = car;
}

void BoostPad::_PostTickUpdate(float tickTime, const MutatorConfig& mutatorConfig) {
	using namespace RLConst::BoostPads;

	uint32_t lockedCarID = 0;
	if (_internalState.curLockedCar) {
		lockedCarID = _internalState.curLockedCar->id;

		if (_internalState.isActive) {
			float boostToAdd = config.isBig ? BOOST_AMOUNT_BIG : BOOST_AMOUNT_SMALL;
			_internalState.curLockedCar->_internalState.boost = RS_MIN(_internalState.curLockedCar->_internalState.boost + boostToAdd, RLConst::BOOST_MAX);

			_internalState.isActive = false;
			_internalState.cooldown = config.isBig ? mutatorConfig.boostPadCooldown_Big : mutatorConfig.boostPadCooldown_Small;
		}
	}

	_internalState.prevLockedCarID = lockedCarID;
}

RS_NS_END
