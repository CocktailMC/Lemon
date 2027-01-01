#pragma once
#include <algorithm>
#include <cmath>
#include <cstdint>

namespace lemon {

// The input and saved value stay in exact tenths of a GiB. Only the
// presentation has inertia. New samples change the force, not the velocity.
class DialMotion {
    struct Spring {
        double position = 0, velocity = 0;

        // Analytic damped spring for a constant goal between input samples.
        // A zero oscillation frequency gives critical damping (no ringing).
        void advance(double goal, double dt, double decay, double frequency) {
            const double offset = position - goal;
            const double envelope = std::exp(-decay * dt);
            const double c = std::cos(frequency * dt);
            const double s = frequency ? std::sin(frequency * dt) / frequency : dt;
            const double stiffness = decay * decay + frequency * frequency;
            position = goal + envelope * (offset * c + (velocity + decay * offset) * s);
            velocity = envelope * (velocity * c - (decay * velocity + stiffness * offset) * s);
            if (std::abs(position - goal) < .004 && std::abs(velocity) < .07)
                *this = {goal, 0};
        }

        void constrain(double low, double high) {
            if (position < low || position > high)
                *this = {std::clamp(position, low, high), 0};
        }
        bool moving(double goal) const { return position != goal || velocity != 0; }
    };

    Spring slider, wheel, grip;
    double target = 0;
    bool held = false;
    std::uint64_t last = 0;

    // Catch each notch, especially whole GiB marks. Fade the effect on
    // fast sweeps so the handle and drum don't stutter at high speed.
    static double detent(const Spring& part, double weight) {
        const double nearest = std::round(part.position);
        const double offset = part.position - nearest;
        const double speed = part.velocity / 12;
        const double strength = (std::fmod(nearest, 10) == 0 ? .85 : .52) / (1 + speed * speed);
        return part.position - weight * strength * offset * (1 - 4 * offset * offset);
    }

public:
    void reset(double value, std::uint64_t now) {
        slider = wheel = {value, 0};
        grip = {};
        held = false;
        target = value;
        last = now;
    }

    void update(double goal, double low, double high, bool dragging, std::uint64_t now) {
        // Advance to the sample time using the *previous* goal. Time spent
        // idle before a click must never be counted towards the new movement.
        if (now > last && active()) {
            const double dt = double(now - last) / 1000.;
            // The handle leads the drum. A little travel past the notch is
            // allowed on the handle, never past either end of the track.
            slider.advance(target, dt, held ? 20 : 14, held ? 15 : 10);
            slider.constrain(low, high);
            wheel.advance(target, dt, held ? 17 : 15, 0);
            wheel.constrain(low, high);
            grip.advance(held ? 1 : 0, dt, 22, 14);
        }
        target = std::clamp(goal, low, high);
        held = dragging;
        last = now;
    }

    bool active() const {
        return slider.moving(target) || wheel.moving(target) || grip.moving(held ? 1 : 0);
    }

    // Render for the next presentation, so the first input frame already
    // moves. Keep the actual springs at the last input time for reversals.
    DialMotion forDisplay(double low, double high) const {
        auto pose = *this;
        pose.update(target, low, high, held, last + 16);
        return pose;
    }

    double handle() const { return detent(slider, 1); }
    double number() const { return detent(wheel, .65 * grip.position); }
    double pressure() const { return grip.position; }
};
} // namespace lemon
