#pragma once
#include "window_bar.hpp"
#include "dial_motion.hpp"
#include <cstdint>
#include <cstring>
#include <string>

namespace lemon {
// Layout and units match MemoryView and Ruler in Rust. The font sheet is owned
// by Art for the lifetime of the native loop. Values are tenths of a GiB.
struct MemoryView {
    const unsigned char* sheet;
    uint32_t value, min, max;
    struct Track { int x,y,width; bool home; } track;

    uint32_t at(float logicalX) const {
        double part=std::clamp((double(logicalX)-track.x)/track.width,0.,1.);
        return min+uint32_t(std::round(part*(max-min)));
    }
};

class MemoryDial {
    // Source cells in src/art.rs digit_sheet(). Only the visible rows of each
    // wheel are copied. No SVG parsing, full-window upload or disk IO per tick.
    static constexpr int sheetWidth=920, height=100, digitWidth=68, dotWidth=30, unitWidth=88;
    std::unique_ptr<SDL_Surface, decltype(&SDL_DestroySurface)> strip{nullptr,SDL_DestroySurface};
    DialMotion motion;
    bool visible=false, home=false;

    static std::string label(uint32_t steps) {
        return std::to_string(steps/10)+"."+char('0'+steps%10);
    }
    static int width(const std::string& label) {
        return (int(label.size())-1)*digitWidth+dotWidth+unitWidth;
    }

    // Moving up reveals the next digit at the bottom. Decreasing traverses
    // the same pair in reverse, including carries such as 9.9 -> 10.0.
    void compose(const MemoryView& v, double position) {
        uint32_t step=uint32_t(position);
        int shift=int(std::round((position-step)*height));
        auto low=label(step), high=shift ? label(step+1) : low;
        int w=width(high);
        if (!strip || strip->w!=w) {
            strip.reset(SDL_CreateSurface(w,height,SDL_PIXELFORMAT_RGBA32));
            if (!strip) throw std::runtime_error(SDL_GetError());
        }
        bool carry=low.size()!=high.size();
        if (carry) {
            Uint32 paper;
            std::memcpy(&paper,v.sheet,sizeof paper);
            SDL_FillSurfaceRect(strip.get(),nullptr,paper);
        }
        // Only changed columns move. At powers of ten the two rows have
        // different widths and must each respect their own alignment.
        for (int j=0;j<height;j++) {
            int row=j+shift;
            const auto& text=row<height ? low : high;
            auto* dest=static_cast<unsigned char*>(strip->pixels)+j*strip->pitch;
            int x=home ? 0 : w-width(text);
            auto cell=[&](int src,int size,bool moving) {
                int sy=moving ? row%height : j;
                std::memcpy(dest+x*4,v.sheet+(sy*sheetWidth+src)*4,size*4);
                x+=size;
            };
            for (size_t i=0;i<text.size();i++) {
                char c=text[i];
                bool moving=carry || low[i]!=high[i];
                if (c=='.') cell(801,dotWidth,moving);
                else cell((c-'0')*80+6,digitWidth,moving);
            }
            cell(832,unitWidth,carry && home);
        }
    }

public:
    void update(const MemoryView& v, uint32_t steps, bool dragging, bool reduced, Uint64 now) {
        bool reset=!visible || home!=v.track.home;
        visible=v.sheet!=nullptr;
        if (!visible) return;
        home=v.track.home;
        if (reset || reduced) motion.reset(steps,now);
        else motion.update(steps,v.min,v.max,dragging,now);
    }
    bool active() const {return visible && motion.active();}

    void draw(Frame f,const MemoryView& v,Rect hero,float scale,float opacity,bool dark) {
        if (!visible) return;
        const auto pose=motion.forDisplay(v.min,v.max);
        compose(v,pose.number());
        float factor=std::min(home ? 1.f : 76.f/108.f,480.f/strip->w);
        float x=home ? 741.f : 1192.f-(strip->w-unitWidth)*factor;
        float y=(home ? 333.f : 520.f)-89*factor;
        gfx::raster(f.raw,{hero.x+x*scale,hero.y+y*scale,strip->w*factor*scale,height*factor*scale},strip.get(),opacity);

        auto rect=[&](float a,float b,float w,float h,Uint32 color) {
            gfx::translucent(f.raw,{hero.x+a*scale,hero.y+b*scale,w*scale,h*scale},color,0,opacity);
        };
        const auto& track=v.track;
        float ratio=float((pose.handle()-v.min)/std::max(1u,v.max-v.min));
        float mark=track.x+track.width*ratio;
        const Uint32 ink=dark ? 0xf6f6f3 : 0x141414;
        float travel=4.f*float(pose.pressure());
        float top=track.y-(home ? 37 : 39)+travel;
        float h=(home ? 45 : 48)-travel;
        rect(track.x,track.y,mark-track.x,4,ink);
        rect(mark-8,top,16,h,ink);
        rect(mark-6.4f,top+1.6f,12.8f,h-3.2f,0xffe41e);
        rect(mark-.8f,top+8,1.6f,h-17,0x141414);
    }
};
} // namespace lemon
