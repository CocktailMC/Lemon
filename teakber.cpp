// Rust owns the control list and strings until the next synchronous update.
#include <tessel/tessel.hpp>
#include "vendor/Tessel/src/window.hpp"
#include "window_bar.hpp"
#include "memory_dial.hpp"
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <memory>
#include <string>

using namespace tessel;
// Hit types emitted by App::update. The page itself is rendered by Rust.
enum class Kind : int { Target, Ruler };
struct Control { Rect rect; Kind kind; };
struct View {
    const unsigned char *rgba; // null if the previous background is still valid
    const Control *controls;
    size_t count;
    int depth, section;
    Rect indicator;
    lemon::MemoryView memory;
    bool dark;
    bool editing;
    bool reduceMotion, settings;
};

namespace {
using namespace lemon;
using Update = bool (*)(void*, int, const char*, View*);
struct Client {
    void* context;
    Update update;
    Uint8* icon;
    Uint32 iconSize;
};

void setWindowIcon(SDL_Window* window, const Client& client) {
    const int size = static_cast<int>(client.iconSize);
    std::unique_ptr<SDL_Surface, decltype(&SDL_DestroySurface)> icon(
        SDL_CreateSurfaceFrom(size, size, SDL_PIXELFORMAT_RGBA32, client.icon, size * 4),
        SDL_DestroySurface);
    // On older compositors the installed .desktop entry supplies the icon.
    if (!icon || !SDL_SetWindowIcon(window, icon.get())) {
        SDL_LogDebug(SDL_LOG_CATEGORY_VIDEO, "Window icon: %s", SDL_GetError());
        SDL_ClearError();
    }
}

void configureDesktop(const char* appId, const char* driver) {
    // SDL consults the app ID when creating both xdg_toplevel and WM_CLASS.
    // Tessel initializes SDL inside runWindow, so configure it before then.
    SDL_SetAppMetadata("Cocktail Lemon", nullptr, appId);
    if (driver) {
        SDL_SetHintWithPriority(SDL_HINT_VIDEO_DRIVER, driver, SDL_HINT_OVERRIDE);
    } else if (!SDL_GetHint(SDL_HINT_VIDEO_DRIVER)) {
        const char* session = SDL_getenv("XDG_SESSION_TYPE");
        const bool x11 = (session && SDL_strcasecmp(session, "x11") == 0) ||
            (!SDL_getenv("WAYLAND_DISPLAY") && !SDL_getenv("WAYLAND_SOCKET") && SDL_getenv("DISPLAY"));
        SDL_SetHint(SDL_HINT_VIDEO_DRIVER, x11 ? "x11,wayland" : "wayland,x11");
    }
}

struct Layout {
    float width, height;
    TitleBar bar{width,height};
    float scale = bar.scale;
    Rect hero{(width - 1440*scale)/2, (height - 900*scale)/2, 1440*scale, 900*scale};

    bool small() const { return width < minWidth || height < minHeight; }

    Rect bounds(const Control& c) const {
        auto r = c.rect;
        return {hero.x+r.x*scale, (r.y<90 ? 0 : hero.y)+r.y*scale, r.w*scale, r.h*scale};
    }

    int hit(const View& v, float mx, float my) const {
        if (small()) return -1;
        for (size_t i=0; i<v.count; ++i) {
            const auto& c = v.controls[i];
            auto r = bounds(c);
            if (mx >= r.x && mx < r.x+r.w && my >= r.y && my < r.y+r.h)
                return static_cast<int>(i);
        }
        return -1;
    }
};

Layout layout(SDL_Window* window) {
    int w, h;
    if (!SDL_GetWindowSize(window, &w, &h)) throw std::runtime_error(SDL_GetError());
    return {float(w), float(h)};
}

// Tessel keeps shared images resident in its Vulkan frame slots. Copy only
// changed pixels into an immutable surface independent of the Rust buffer.
using Image=std::shared_ptr<SDL_Surface>;
struct Artwork {
    Image header, body;
};
constexpr int headerHeight=90;

Image snapshot(const unsigned char* rgba,int height) {
    std::shared_ptr<SDL_Surface> image(
        SDL_CreateSurface(1440, height, SDL_PIXELFORMAT_RGBA32), SDL_DestroySurface);
    if (!image) throw std::runtime_error(SDL_GetError());
    for (int y=0; y<height; ++y)
        SDL_memcpy(static_cast<unsigned char*>(image->pixels) + y*image->pitch,
                   rgba + y*1440*4, 1440*4);
    return image;
}

Image crop(const Image& src, int x, int y, int w, int h) {
    Image dest(SDL_CreateSurface(w,h,SDL_PIXELFORMAT_RGBA32), SDL_DestroySurface);
    if (!dest) throw std::runtime_error(SDL_GetError());
    for(int j=0;j<h;++j)
        SDL_memcpy(static_cast<Uint8*>(dest->pixels)+j*dest->pitch,
                   static_cast<Uint8*>(src->pixels)+(y+j)*src->pitch+x*4,w*4);
    return dest;
}

// Retain the outgoing surface only during the slide. The static shell masks
// the moving right pane without re-rasterizing the SVG on animation ticks.
struct Slide {
    static constexpr int edge=410, top=254, bottom=820, span=bottom-top;
    Image previous, pane, upper, lower, sidebar;
    MemoryView memory{};
    MemoryDial oldDial;
    Tween progress;
    int direction=0;
    bool vertical=false, horizontal=false;
    int paneTop=top;
    // Section ranges mirror App::scene. Keep the tab bar and sidebar still.
    static int tabSet(int section) {
        if (section>=200 && section<300) return 2;
        if (section>=100 && section<200) return 1;
        return 0;
    }

    bool active(Uint64 now) const { return previous && progress.active(now); }
    void clear() {
        previous.reset(); pane.reset(); upper.reset(); lower.reset(); sidebar.reset();
    }
    void update(const View& before,const View& view,const Artwork& old,const Artwork& next,Uint64 requested){
        Uint64 now=SDL_GetTicks();
        int dir=0;
        if (view.indicator.x!=before.indicator.x) dir=view.indicator.x>before.indicator.x?1:-1;
        else if(view.depth!=before.depth) dir=view.depth>before.depth?1:-1;
        else if(view.section!=before.section) dir=view.section>before.section?1:-1;
        if(view.reduceMotion || view.dark!=before.dark){ clear(); return; }
        if(dir && old.body) {
            const bool across=tabSet(view.section) && tabSet(view.section)==tabSet(before.section)
                && before.depth==view.depth && before.indicator.x==view.indicator.x;
            const bool up=before.settings && view.settings && !across;
            const int y=across ? (view.section==200 || before.section==200 ? 206 : 332) : top;
            float start=active(now) && direction==-dir && !vertical && !up &&
                horizontal==across && paneTop==y ? 1.f-progress.value(now) : 0;
            clear();
            direction=dir;
            vertical=up;
            horizontal=across;
            paneTop=y;
            memory=before.memory;
            oldDial.update(memory,memory.value,false,true,now);
            previous=(up||across) ? crop(old.body,edge,y-headerHeight,1440-edge,bottom-y) : old.body;
            // Include the first few ms spent preparing the view. Even on a cache
            // hit the first presented frame should already show some motion.
            Uint64 elapsed=std::clamp<Uint64>(now-requested,2,10);
            progress={start,1.f,now-std::min(elapsed,now),
                      Uint64(std::max(80.f,(across?245.f:up?290.f:310.f)*(1.f-start)))};
        }
        if((vertical || horizontal) && active(now)) {
            pane=crop(next.body,edge,paneTop-headerHeight,1440-edge,bottom-paneTop);
            upper=crop(next.body,0,0,1440,paneTop-headerHeight);
            lower=crop(next.body,0,bottom-headerHeight,1440,900-bottom);
            sidebar=crop(next.body,0,paneTop-headerHeight,edge,bottom-paneTop);
        }
    }
};

void paint(Frame f, const View& v, const Layout& layout,
           const Artwork& background, int hovered, const Motion& motion, MemoryDial& dial, Slide& slide, Uint64 now) {
    const auto bg = v.dark ? 0x141414u : 0xf6f6f3u;
    const auto ink = v.dark ? 0xf6f6f3u : 0x141414u;
    const auto accent = 0xffe41eu;
    const float width=layout.width, height=layout.height;
    f.fill({0,0,width,height},bg);
    if (layout.small()) {
        f.text({16,16,width-32,32},"请放大窗口至 540 × 338",16,ink);
        return;
    }
    auto hero=layout.hero;
    const float scale=layout.scale, header=headerHeight*scale;
    float entering=1-motion.reveal.value(now);
    float leaving=motion.exit.value(now);
    const float opacity=(1-.18f*entering)*(1-.65f*leaving);
    const bool moving=slide.active(now);
    const float t=slide.progress.value(now);
    auto draw=[&](const Image& image,float x,float y){
        detail::cachedRaster(f.raw,{hero.x+x*scale,hero.y+y*scale,image->w*scale,image->h*scale},image,opacity);
    };
    auto drum=[&](MemoryDial& d,const MemoryView& mem,float dx,float dy){
        d.draw(f,mem,{hero.x+dx*scale,hero.y+dy*scale,hero.w,hero.h},scale,opacity,v.dark);
    };
    if(moving && slide.horizontal) {
        constexpr int span=1440-Slide::edge;
        const float dx=-slide.direction*std::round(t*span);
        const float next=dx+slide.direction*span;
        draw(slide.previous,Slide::edge+dx,slide.paneTop);
        draw(slide.pane,Slide::edge+next,slide.paneTop);
        drum(slide.oldDial,slide.memory,dx,0);
        drum(dial,v.memory,next,0);
        draw(slide.upper,0,headerHeight);
        draw(slide.sidebar,0,slide.paneTop);
        draw(slide.lower,0,Slide::bottom);
        if(hero.x>0) {
            f.fill({0,0,hero.x,height},bg);
            f.fill({hero.x+hero.w,0,hero.x,height},bg);
        }
    }else if(moving && slide.vertical) {
        float dy=std::round(-t*Slide::span);
        draw(slide.previous,Slide::edge,Slide::top+dy);
        draw(slide.pane,Slide::edge,Slide::bottom+dy);
        drum(slide.oldDial,slide.memory,0,dy);
        drum(dial,v.memory,0,Slide::span+dy);
        draw(slide.upper,0,headerHeight);
        draw(slide.sidebar,0,Slide::top);
        draw(slide.lower,0,Slide::bottom);
        f.fill({0,0,width,hero.y+header},bg);
        if(hero.y>0) f.fill({0,hero.y+hero.h,width,hero.y},bg);
    }else{
        float dx=0;
        if(moving){
            float oldX=-slide.direction*std::round(t*1440);
            dx=oldX+slide.direction*1440;
            draw(slide.previous,oldX,headerHeight);
            drum(slide.oldDial,slide.memory,oldX,0);
        }
        draw(background.body,dx,headerHeight);
        drum(dial,v.memory,dx,0);
        if(moving && hero.x>0){
            f.fill({0,0,hero.x,height},bg);
            f.fill({hero.x+hero.w,0,hero.x,height},bg);
        }
    }
    detail::cachedRaster(f.raw,{hero.x,0,hero.w,header},background.header,1.f);
    f.fill({hero.x+motion.tabX.value(now)*scale, v.indicator.y*scale,
            motion.tabWidth.value(now)*scale, v.indicator.h*scale},accent);
    if (!moving && !v.reduceMotion && hovered>=0 && v.controls[hovered].kind!=Kind::Ruler) {
        const auto& c=v.controls[hovered];
        auto r=layout.bounds(c);
        if(c.rect.y==727) detail::translucent(f.raw,r,accent,0,.14f);
        else if(c.rect.y>76) detail::translucent(f.raw,r,ink,0,.045f);
    }
}

// Use Tessel's native window loop so motion samples can be coalesced before
// submitting a frame. Only clicks and worker updates need a new Rust view.
void loop(SDL_Window* window, ct_frame* raw, void* data) {
    auto& client = *static_cast<Client*>(data);
    WindowFrame frame(window);
    SDL_Rect usable{};
    if (SDL_GetDisplayUsableBounds(SDL_GetDisplayForWindow(window), &usable) &&
        (usable.w < 1152 || usable.h < 720))
        SDL_MaximizeWindow(window);
    setWindowIcon(window, client);
    Motion motion;
    MemoryDial dial;
    View view{};
    Artwork background;
    Slide slide;
    Button held=None, previousHot=None;
    Uint64 lastTitleClick=0, lastHit=0;
    float lastX=0,lastY=0;
    bool minimized=false;
    auto geometry = layout(window);
    std::unique_ptr<SDL_Cursor, decltype(&SDL_DestroyCursor)> pointer(
        SDL_CreateSystemCursor(SDL_SYSTEM_CURSOR_POINTER), SDL_DestroyCursor);
    float mx=-1, my=-1;
    if (SDL_GetMouseFocus() == window) SDL_GetMouseState(&mx, &my);
    float touchX=0, touchY=0;
    bool swiping=false;
    Uint64 lastHorizontalWheel=0;
    int pressed=-1, hovered=-1, click=-1;
    bool refresh=true, redraw=true;
    bool dragging=false, rulerFocus=false;
    std::string key;
    uint32_t preview=0;
    auto adjust = [&] {
        auto next=view.memory.at((mx-geometry.hero.x)/geometry.scale);
        redraw |= preview!=next;
        preview=next;
    };
    for (;;) {
        if (refresh) {
            const auto requested = SDL_GetTicks();
            const auto oldCount = view.count;
            auto before=view;
            if (!client.update(client.context, click, key.c_str(), &view)) return;
            // A worker may report progress while its page is hidden.
            // Draining that update does not require a new Vulkan frame.
            redraw |= view.rgba || !key.empty() || click >= 0;
            key.clear();
            if (view.editing && !SDL_TextInputActive(window)) SDL_StartTextInput(window);
            if (!view.editing && SDL_TextInputActive(window)) SDL_StopTextInput(window);
            if (oldCount != view.count) pressed = -1;
            if (view.rgba) {
                Artwork next{snapshot(view.rgba,headerHeight),snapshot(view.rgba+1440*headerHeight*4,900-headerHeight)};
                slide.update(before,view,background,next,requested);
                background=std::move(next);
                if(view.depth!=before.depth || before.indicator.x!=view.indicator.x || view.section!=before.section) {
                    rulerFocus=dragging=false;
                    pressed=-1;
                }
            }
            frame.regions.controls.clear();
            for (size_t i=0; i<view.count; ++i) {
                auto& c=view.controls[i];
                if (c.kind==Kind::Target && c.rect.y<headerHeight)
                    frame.regions.controls.push_back(c.rect);
            }
            click = -1;
            refresh = false;
        }
        auto now=SDL_GetTicks();
        auto hot=geometry.bar.hit(mx,my);
        int hit = hot==None ? geometry.hit(view,mx,my) : -1;
        motion.update(view.indicator,hot,held,view.reduceMotion,now);
        dial.update(view.memory,dragging ? preview : view.memory.value,dragging,view.reduceMotion,now);
        if (motion.pending!=None && !motion.exit.active(now)) {
            if (motion.pending==Close) return;
            SDL_MinimizeWindow(window);
            motion.pending=None;
            motion.exit={};
            redraw=true;
        }
        if (!slide.active(now)) slide.clear();
        bool animating=motion.active(now) || dial.active() || slide.active(now);
        if (!minimized && (redraw || hit!=hovered || hot!=previousHot || animating)) {
            bool hand=hit>=0 || hot!=None;
            if (pointer && hand!=(hovered>=0 || previousHot!=None))
                SDL_SetCursor(hand ? pointer.get() : SDL_GetDefaultCursor());
            hovered=hit;
            previousHot=hot;
            detail::beginFrame(raw,int(geometry.width),int(geometry.height));
            Frame canvas{raw};
            paint(canvas,view,geometry,background,hovered,motion,dial,slide,now);
            drawControls(canvas,geometry.bar,motion,view.dark,frame.maximized(),now);
            detail::presentFrame(raw);
            // Keep a final frame scheduled so a tween lands exactly at its endpoint.
            redraw=animating;
        }
        SDL_Event event{};
        if ((!minimized && animating) || motion.pending!=None) {
            int delay=std::max(1,16-int(SDL_GetTicks()-now));
            if (!SDL_WaitEventTimeout(&event,delay)) continue;
        } else if (!SDL_WaitEvent(&event)) throw std::runtime_error(SDL_GetError());
        // Bound each batch, and stop on a click so later input uses the new layout.
        bool waitedForInput = false;
        for (int n=0; n<256; ++n) {
            switch (event.type) {
            case SDL_EVENT_QUIT:
                return;
            case SDL_EVENT_WINDOW_CLOSE_REQUESTED:
                if (minimized) return;
                motion.dismiss(Close,view.reduceMotion,SDL_GetTicks());
                break;
            case SDL_EVENT_WINDOW_MINIMIZED:
                minimized=true;
                break;
            case SDL_EVENT_WINDOW_RESTORED:
            case SDL_EVENT_WINDOW_MAXIMIZED:
                minimized=false;
                geometry=layout(window);
                if (!view.reduceMotion) motion.appear(SDL_GetTicks());
                redraw=true;
                break;
            case SDL_EVENT_WINDOW_HIT_TEST: {
                // X11 consumes mouse-down for window moves and reports this event instead.
                float x,y;
                SDL_GetMouseState(&x,&y);
                Uint64 t=event.window.timestamp/SDL_NS_PER_MS;
                // Core X11 and XInput2 can report the same press to SDL.
                if (lastHit && t-lastHit<25) break;
                lastHit=t;
                if (frame.regions.test(geometry.bar,x,y,frame.maximized())==SDL_HITTEST_DRAGGABLE) {
                    if (lastTitleClick && t-lastTitleClick<=400 && std::hypot(x-lastX,y-lastY)<=6) {
                        frame.toggleSize();
                        lastTitleClick=0;
                    } else {
                        lastTitleClick=t;
                        lastX=x;
                        lastY=y;
                    }
                } else lastTitleClick=0;
                break;
            }
            case SDL_EVENT_WINDOW_EXPOSED:
                redraw = true;
                break;
            case SDL_EVENT_WINDOW_FOCUS_GAINED:
                // The user may have modified files in another window.
                key="refresh";
                break;
            case SDL_EVENT_USER:
                refresh = true;
                break;
            case SDL_EVENT_TEXT_INPUT:
                if (view.editing && event.text.text) key=std::string("text:")+event.text.text;
                break;
            case SDL_EVENT_DROP_FILE:
                if (event.drop.data) key=std::string("drop:")+event.drop.data;
                break;
            case SDL_EVENT_MOUSE_WHEEL: {
                if (dragging) break;
                if (Slide::tabSet(view.section) && std::abs(event.wheel.x)>std::abs(event.wheel.y)) {
                    const auto stamp=SDL_GetTicks();
                    if (!lastHorizontalWheel || stamp-lastHorizontalWheel>180)
                        key=event.wheel.x>0?"right":"left";
                    lastHorizontalWheel=stamp;
                    break;
                }
                if (!event.wheel.y) break;
                int target=geometry.hit(view,mx,my);
                if (target>=0 && view.controls[target].kind==Kind::Ruler)
                    key=event.wheel.y>0 ? "plus" : "minus";
                else key=event.wheel.y<0?"wheel+":"wheel-";
                break;
            }
            case SDL_EVENT_KEY_DOWN: {
                auto code=event.key.key;
                if (dragging) {
                    if (code==SDLK_ESCAPE) {dragging=false; redraw=true;}
                    break;
                }
                if (event.key.mod & SDL_KMOD_CTRL) {
                    if (code==SDLK_R && !event.key.repeat) key="refresh";
                    if (view.editing && code==SDLK_A) key="select-all";
                    if (view.editing && code==SDLK_V) {
                        if (char* copy=SDL_GetClipboardText()) {
                            key=std::string("text:")+copy;
                            SDL_free(copy);
                        }
                    }
                    break;
                }
                if (code==SDLK_BACKSPACE && view.editing) key="backspace";
                else if (code==SDLK_ESCAPE) {key="escape"; rulerFocus=false;}
                else if (rulerFocus && (code==SDLK_LEFT || code==SDLK_DOWN)) key="minus";
                else if (rulerFocus && (code==SDLK_RIGHT || code==SDLK_UP)) key="plus";
                else if (rulerFocus && code==SDLK_HOME) key="memory:"+std::to_string(view.memory.min);
                else if (rulerFocus && code==SDLK_END) key="memory:"+std::to_string(view.memory.max);
                else if (!event.key.repeat) {
                    if (code==SDLK_RETURN || code==SDLK_KP_ENTER) key="enter";
                    else if (!view.editing && code==SDLK_SLASH) key="slash";
                    else if (!view.editing && code==SDLK_LEFT) key="left";
                    else if (!view.editing && code==SDLK_RIGHT) key="right";
                }
                break;
            }
            case SDL_EVENT_WINDOW_MOVED:
                lastTitleClick=0;
                break;
            case SDL_EVENT_WINDOW_RESIZED:
            case SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED:
                swiping=false;
                geometry = layout(window);
                redraw = true;
                pressed = -1;
                held=None;
                dragging = false;
                break;
            case SDL_EVENT_WINDOW_FOCUS_LOST:
            case SDL_EVENT_WINDOW_MOUSE_LEAVE:
                swiping=false;
                redraw |= dragging;
                held=None;
                pressed = -1;
                dragging = false;
                mx = my = -1;
                break;
            case SDL_EVENT_MOUSE_MOTION:
                mx = event.motion.x;
                my = event.motion.y;
                if (dragging) {
                    // Only render the latest drag position before a release or key.
                    SDL_Event next{};
                    while (SDL_PeepEvents(&next,1,SDL_PEEKEVENT,SDL_EVENT_FIRST,SDL_EVENT_LAST)>0
                           && next.type==SDL_EVENT_MOUSE_MOTION
                           && SDL_PeepEvents(&next,1,SDL_GETEVENT,SDL_EVENT_MOUSE_MOTION,SDL_EVENT_MOUSE_MOTION)>0) {
                        mx=next.motion.x;
                        my=next.motion.y;
                    }
                    adjust();
                }
                break;
            case SDL_EVENT_MOUSE_BUTTON_DOWN:
            case SDL_EVENT_MOUSE_BUTTON_UP: {
                if (event.button.button != SDL_BUTTON_LEFT) break;
                mx = event.button.x;
                my = event.button.y;
                bool down=event.type==SDL_EVENT_MOUSE_BUTTON_DOWN;
                auto button=geometry.bar.hit(mx,my);
                if (motion.pending!=None) break;
                if (!down && dragging) {
                    // The preview stays in the native frame loop. Only commit
                    // the final value once, even across hundreds of samples.
                    adjust();
                    dragging=false;
                    key="memory:"+std::to_string(preview);
                    break;
                }
                if (down && event.button.clicks==2 &&
                    frame.regions.test(geometry.bar,mx,my,frame.maximized())==SDL_HITTEST_DRAGGABLE) {
                    frame.toggleSize();
                    break;
                }
                if (down) lastTitleClick=0;
                if (button!=None || held!=None) {
                    if (down) {
                        held=button;
                        rulerFocus=false;
                    } else {
                        if (button==held && held!=None) {
                            if (held==Maximize) frame.toggleSize();
                            else motion.dismiss(held,view.reduceMotion,SDL_GetTicks());
                        }
                        held=None;
                    }
                    pressed=-1;
                    dragging=false;
                    redraw=true;
                    break;
                }
                // SDL synthesizes a left mouse button for the primary finger.
                // Page only on release so a swipe never activates a row.
                if (down) {
                    swiping=event.button.which==SDL_TOUCH_MOUSEID && my>=90*geometry.scale;
                    touchX=mx;
                    touchY=my;
                } else if (swiping) {
                    swiping=false;
                    const float dx=mx-touchX, dy=my-touchY;
                    if (std::max(std::abs(dx),std::abs(dy))>=36) {
                        pressed=-1;
                        if (std::abs(dy)>std::abs(dx)) key=dy<0?"wheel+":"wheel-";
                        else key=dx<0?"right":"left";
                        break;
                    }
                }
                int target = geometry.hit(view, mx, my);
                if (down) {
                    dragging=rulerFocus=target>=0 && view.controls[target].kind==Kind::Ruler;
                    pressed=dragging ? -1 : target;
                    if (dragging) { swiping=false; adjust(); }
                    else if (target<0 && view.editing && view.depth==0) key="enter";
                } else {
                    if (target >= 0 && target == pressed) {
                        click = target;
                        refresh = true;
                    }
                    pressed = -1;
                }
                break;
            }
            }
            if (!key.empty()) refresh=true;
            if (click >= 0 || !key.empty() || n == 255 || motion.pending!=None) break;
            if (SDL_PollEvent(&event)) continue;
            // A motion and its click may arrive in separate SDL batches. Give
            // hover-only changes a short grace period; never hold a click.
            if (redraw || refresh || waitedForInput || geometry.hit(view,mx,my) == hovered) break;
            waitedForInput = true;
            if (!SDL_WaitEventTimeout(&event, 3)) break;
        }
    }
}
}

extern "C" void lemon_redraw() {
    SDL_Event event{};
    event.type = SDL_EVENT_USER;
    SDL_PushEvent(&event);
}

extern "C" int lemon_run_desktop(const char* font, const char* appId, const char* driver,
                                 Uint8* icon, Uint32 iconSize, void* context, Update update) noexcept {
    configureDesktop(appId, driver);
    Client client{context, update, icon, iconSize};
    int result = detail::runWindow("Cocktail Lemon",1152,720,font,nullptr,&client,loop);
    if (result) std::fprintf(stderr, "Tessel: %s\n",ct_error());
    return result;
}
