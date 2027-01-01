#include "../dial_motion.hpp"
#include <cassert>

using lemon::DialMotion;

int main() {
    // A click after a long idle still starts at rest. The drum trails the
    // handle and rolls through a single notch instead of jumping to it.
    DialMotion dial;
    dial.reset(20, 0);
    dial.update(21, 10, 154, false, 5000);
    assert(dial.active() && dial.number() == 20);
    auto first = dial.forDisplay(10, 154);
    assert(first.number() > 20.01 && first.number() < 20.1 && dial.number() == 20);
    dial.update(21, 10, 154, false, 5100);
    assert(dial.number() > 20.3 && dial.number() < 20.6);
    assert(dial.handle() > dial.number() && dial.handle() < 21);
    dial.update(21, 10, 154, false, 5500);
    assert(dial.number() > 20.99 && dial.number() <= 21);
    dial.update(21, 10, 154, false, 5800);
    assert(!dial.active() && dial.number() == 21 && dial.handle() == 21);

    // A reversal preserves velocity even when several input events arrive
    // within one frame. Different refresh rates yield the same trajectory.
    dial.reset(30, 0);
    dial.update(90, 10, 154, true, 0);
    auto slow = dial;
    for (int ms = 5; ms < 80; ms += 5) dial.update(90, 10, 154, true, ms);
    dial.update(30, 10, 154, true, 80);
    slow.update(30, 10, 154, true, 80);
    assert(std::abs(dial.handle() - slow.handle()) < 1e-8);
    assert(std::abs(dial.number() - slow.number()) < 1e-8);
    dial.update(30, 10, 154, true, 85);
    assert(dial.handle() > slow.handle() && dial.number() > slow.number());
    dial.update(30, 10, 154, true, 1000);
    assert(!dial.active() && dial.pressure() == 1 && dial.number() == 30);
    dial.update(30, 10, 154, false, 1000);
    assert(dial.active());
    dial.update(30, 10, 154, false, 1600);
    assert(!dial.active() && dial.pressure() == 0);

    // Under the same slow input a whole-GiB notch resists leaving more
    // strongly than a fractional notch. The catch works in both directions.
    for (int direction : {-1, 1}) {
        auto travel = [direction](int start) {
            DialMotion part;
            part.reset(start, 0);
            part.update(start, 10, 154, true, 0);
            part.update(start + direction, 10, 154, true, 500);
            part.update(start + direction, 10, 154, true, 530);
            return direction * (part.handle() - start);
        };
        assert(travel(20) > 0 && travel(20) < travel(25));
    }

    // Hard stops must contain even a full-width flick in either direction.
    for (int goal : {154, 10}) {
        dial.reset(164 - goal, 0);
        for (int ms = 0; ms <= 1200; ms += 8) {
            dial.update(goal, 10, 154, ms < 40, ms);
            assert(dial.handle() >= 10 && dial.handle() <= 154);
            assert(dial.number() >= 10 && dial.number() <= 154);
        }
        assert(!dial.active() && dial.handle() == goal && dial.number() == goal);
    }

    // Switching pages or enabling reduced motion discards all momentum.
    dial.update(86, 10, 154, true, 1300);
    dial.update(86, 10, 154, true, 1360);
    dial.reset(47, 1360);
    assert(!dial.active() && dial.number() == 47 && dial.handle() == 47 && dial.pressure() == 0);
}
