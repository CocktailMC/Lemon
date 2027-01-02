#pragma once

#include <SDL3/SDL.h>
#include <tessel/tessel.hpp>
#include "vendor/Tessel/src/window.hpp"
#include <algorithm>
#include <array>
#include <cmath>
#include <vector>

namespace lemon {
using tessel::Frame;
using tessel::Rect;
namespace gfx = tessel::detail;

inline bool contains(Rect r, float x, float y) {
    return x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h;
}

// All coordinates are logical SDL window units, including on HiDPI displays.
enum Button { None = -1, Minimize, Maximize, Close };

struct TitleBar {
    float width, height;
    float scale = std::min(width / 1440, height / 900);
    float inset = (width - 1440*scale)/2;
    float step = std::clamp(48*scale, 28.f, 56.f);
    float first = std::max(width-56*scale-3*step, inset+1220*scale);
    float right = std::min(width-6, first+3*step);
    float center = 43*scale;

    Rect button(int i) const {
        return {right-(3-i)*step, center-step/2, step, step};
    }
    Button hit(float x, float y) const {
        for (auto i : {Minimize, Maximize, Close})
            if (contains(button(i),x,y)) return i;
        return None;
    }
};

// SDL can request a hit test while pumping native events. Keep a copy of the
// clickable header rectangles, never a pointer into Rust's mutable control list.
struct WindowRegions {
    std::vector<Rect> controls;

    SDL_HitTestResult test(const TitleBar& bar, float x, float y, bool maximized) const {
        if (!maximized) {
            bool left=x<6, right=x>=bar.width-6, top=y<6, bottom=y>=bar.height-6;
            if (top) return left ? SDL_HITTEST_RESIZE_TOPLEFT : right ? SDL_HITTEST_RESIZE_TOPRIGHT : SDL_HITTEST_RESIZE_TOP;
            if (bottom) return left ? SDL_HITTEST_RESIZE_BOTTOMLEFT : right ? SDL_HITTEST_RESIZE_BOTTOMRIGHT : SDL_HITTEST_RESIZE_BOTTOM;
            if (left) return SDL_HITTEST_RESIZE_LEFT;
            if (right) return SDL_HITTEST_RESIZE_RIGHT;
        }
        if (y >= 87*bar.scale || bar.hit(x,y)!=None) return SDL_HITTEST_NORMAL;
        for (auto r : controls)
            if (contains(r,(x-bar.inset)/bar.scale,y/bar.scale)) return SDL_HITTEST_NORMAL;
        return SDL_HITTEST_DRAGGABLE;
    }
    static SDL_HitTestResult SDLCALL callback(SDL_Window* window, const SDL_Point* p, void* data) {
        int w,h;
        if (!SDL_GetWindowSize(window,&w,&h) || w<=0 || h<=0) return SDL_HITTEST_NORMAL;
        return static_cast<WindowRegions*>(data)->test({float(w),float(h)},float(p->x),float(p->y),
                                                       SDL_GetWindowFlags(window)&SDL_WINDOW_MAXIMIZED);
    }
};

inline constexpr int minWidth=540, minHeight=338;

struct WindowFrame {
    SDL_Window* window;
    WindowRegions regions;
    explicit WindowFrame(SDL_Window* w):window(w) {
        if (!SDL_SetWindowBordered(w,false) || !SDL_SetWindowMinimumSize(w,minWidth,minHeight) ||
            !SDL_SetWindowHitTest(w,WindowRegions::callback,&regions))
            throw std::runtime_error(SDL_GetError());
    }
    ~WindowFrame() { SDL_SetWindowHitTest(window,nullptr,nullptr); }

    bool maximized() const { return SDL_GetWindowFlags(window)&SDL_WINDOW_MAXIMIZED; }
    void toggleSize() const {
        if (maximized()) SDL_RestoreWindow(window);
        else SDL_MaximizeWindow(window);
    }
};

// Retarget in place so quick pointer reversals or tab changes never jump.
struct Tween {
    float from=0, to=0;
    Uint64 start=0, duration=0;

    bool active(Uint64 now) const { return now-start<duration; }
    float value(Uint64 now) const {
        if (!active(now)) return to;
        float left=1.f-float(now-start)/float(duration);
        return to+(from-to)*left*left*left;
    }
    void target(float next, Uint64 now, Uint64 ms) {
        if (ms && next==to) return;
        from=value(now);
        to=next;
        start=now;
        duration=ms;
    }
};

struct Motion {
    std::array<Tween,3> hover{};
    Tween tabX, tabWidth, reveal, exit;
    Button pending=None;

    void update(Rect marker, Button hot, Button down, bool reduce, Uint64 now) {
        const bool first=tabWidth.to==0;
        const int slide=first || reduce ? 0 : 185;
        tabX.target(marker.x,now,slide);
        tabWidth.target(marker.w,now,slide);
        if (reduce) reveal.target(1,now,0);
        else if (first) appear(now);
        for (int i=0;i<3;i++)
            hover[i].target(i==hot ? (down==hot ? .65f : 1.f) : 0.f,now,reduce ? 0 : 115);
    }
    void appear(Uint64 now) { reveal={0,1,now,155}; }
    void dismiss(Button b, bool reduce, Uint64 now) {
        pending=b;
        exit.target(1,now,reduce ? 0 : 105);
    }
    bool active(Uint64 now) const {
        return tabX.active(now) || tabWidth.active(now) || reveal.active(now) || exit.active(now) ||
               std::any_of(hover.begin(),hover.end(),[now](auto& t){return t.active(now);});
    }
};

inline void drawControls(Frame f, const TitleBar& bar, const Motion& motion,
                         bool dark, bool maximized, Uint64 now) {
    constexpr Uint32 ink=0x141414, paper=0xf6f6f3;
    const auto cy=std::round(bar.center);
    const float sep=std::round(bar.button(0).x-16*bar.scale);
    f.fill({sep,cy-16*bar.scale,1,32*bar.scale},dark ? 0x535554 : 0xc5c6c3);
    for (auto b : {Minimize,Maximize,Close}) {
        auto box=bar.button(b);
        float cx=std::round(box.x+box.w/2);
        float amount=motion.hover[b].value(now);
        float side=std::round(box.w*(.68f+.17f*amount));
        gfx::translucent(f.raw,{cx-side/2,cy-side/2,side,side},b==Close ? 0xff4d0a : 0xffe41e,0,amount);
        Uint32 color=dark && amount<.5f ? paper : ink;
        int half=std::max(5,int(std::round(box.w*.15f)));
        float line=box.w>=36 ? 2.f : 1.f;
        float x=cx-half, y=cy-half, size=float(2*half);
        if (b==Minimize) {
            f.fill({x,cy+std::round(amount*2),size,line},color);
        } else if (b==Maximize) {
            auto square=[&](float l,float t,float w) {
                f.fill({l,t,w,line},color);
                f.fill({l,t+w-line,w,line},color);
                f.fill({l,t,line,w},color);
                f.fill({l+w-line,t,line,w},color);
            };
            if (maximized) {
                const float gap=std::round(size*.25f);
                f.fill({x+gap,y,size-gap,line},color);
                f.fill({x+size-line,y,line,size-gap},color);
                square(x,y+gap,size-gap);
            } else square(x,y,size);
        } else {
            // Symmetric diagonal strokes with a half-covered pixel on either side.
            for (int j=-half;j<=half;j++) {
                for (int k=-half;k<=half;k++) {
                    int distance=std::abs(std::abs(j)-std::abs(k));
                    if (distance<=1)
                        gfx::translucent(f.raw,{cx+k,cy+j,1,1},color,0,distance ? .5f : 1.f);
                }
            }
        }
    }
}
} // namespace lemon
