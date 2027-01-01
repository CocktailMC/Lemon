// Run only inside the isolated Xvfb display created by latency.sh.
// Measure clicks against a patch of changed pixels, not the mouse or hover line.
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <thread>

extern "C" int XTestFakeButtonEvent(Display*, unsigned, Bool, unsigned long);
using Clock = std::chrono::steady_clock;
using namespace std::chrono_literals;

static Display* display;
static Window root;
// 1152 x 720 launcher centered on the test's 1280 x 800 desktop.
constexpr int left = 64, top = 40;

static void move(int x, int y) {
    XWarpPointer(display, None, root, 0, 0, 0, 0, x + left, y + top);
    XFlush(display);
}

static unsigned sample(int x, int y, int w, int h) {
    auto* image = XGetImage(display, root, x + left, y + top, w, h, AllPlanes, ZPixmap);
    if (!image) std::exit(2);
    unsigned sum = 0;
    for (int j = 0; j < h; ++j)
        for (int i = 0; i < w; ++i)
            sum += XGetPixel(image, i, j) * 31;
    XDestroyImage(image);
    return sum;
}

static void click(const char* tag, int x, int y, int px, int py, int w = 4, int h = 4,
                  std::chrono::milliseconds settle = 400ms) {
    move(x, y);
    XSync(display, false);
    auto before = sample(px, py, w, h);
    auto start = Clock::now();
    XTestFakeButtonEvent(display, 1, true, 0);
    XTestFakeButtonEvent(display, 1, false, 0);
    XFlush(display);
    while (sample(px, py, w, h) == before) {
        if (Clock::now() - start > 10s) {
            std::fprintf(stderr, "Timed out waiting for %s\n", tag);
            std::exit(1);
        }
        std::this_thread::sleep_for(1ms);
    }
    auto ms = std::chrono::duration<double, std::milli>(Clock::now() - start);
    std::printf("%s %.2f ms\n", tag, ms.count());
    std::this_thread::sleep_for(settle);
}

int main() {
    if (!std::getenv("LEMON_TEST_XVFB")) return 2;
    display = XOpenDisplay(nullptr);
    if (!display) return 2;
    root = DefaultRootWindow(display);
    click("library", 460, 35, 56, 119, 225, 48);
    click("grid", 1045, 206, 58, 261, 210, 35);
    click("list", 1087, 206, 58, 261, 210, 35);
    click("home", 363, 35, 89, 169, 175, 60);
    for (int i = 0; i < 3; ++i) {
        click("sakura", 575, 620, 660, 106, 75, 28);
        click("factory", 915, 620, 660, 106, 75, 28);
        click("alpine", 175, 620, 660, 106, 75, 28);
    }
    // Let the previous drum movement finish before measuring the next click.
    std::this_thread::sleep_for(600ms);
    for (int i = 0; i < 3; ++i) {
        click("plus", 1084, 245, 670, 200, 56, 70, 600ms);
        click("minus", 1032, 245, 670, 200, 56, 70, 600ms);
        click("settings", 653, 35, 56, 119, 225, 48);
        click("return-home", 363, 35, 56, 119, 225, 48);
    }
    for (int i = 0; i < 3; ++i) {
        for (int j = 0; j < 100; ++j) {
            move(100 + j * 7, 90);
            std::this_thread::sleep_for(2ms);
        }
        click("after-motion", 653, 35, 56, 119, 225, 48);
        click("return-home", 363, 35, 56, 119, 225, 48);
    }
    XCloseDisplay(display);
}
