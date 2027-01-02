// Exercise SDL's native WM integration inside a private Xvfb + IceWM session.
#include <X11/Xlib.h>
#include <X11/Xatom.h>
#include <X11/Xutil.h>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <thread>

extern "C" int XTestFakeButtonEvent(Display*, unsigned, Bool, unsigned long);
extern "C" int XTestFakeMotionEvent(Display*, int, int, int, unsigned long);
using namespace std::chrono_literals;

static Display* display;
static Window root, app;

static Window findApp(Window parent) {
    char* name=nullptr;
    if (XFetchName(display,parent,&name) && name) {
        bool found=std::strcmp(name,"Cocktail Lemon")==0;
        XFree(name);
        if (found) return parent;
    }
    Window r, p, *children=nullptr, result=None;
    unsigned count=0;
    if (!XQueryTree(display,parent,&r,&p,&children,&count)) return None;
    for (unsigned i=0;i<count && !result;i++) result=findApp(children[i]);
    XFree(children);
    return result;
}

struct Box { int x,y,w,h; bool visible; };
static Box bounds() {
    XWindowAttributes a{};
    XGetWindowAttributes(display,app,&a);
    Window child;
    int x,y;
    XTranslateCoordinates(display,app,root,0,0,&x,&y,&child);
    return {x,y,a.width,a.height,a.map_state==IsViewable};
}

static unsigned long pixel(int x,int y) {
    auto* image=XGetImage(display,app,x,y,1,1,AllPlanes,ZPixmap);
    if (!image) std::exit(2);
    auto color=XGetPixel(image,0,0);
    XDestroyImage(image);
    return color;
}

template<class F> void expect(const char* label,F test) {
    for (int i=0;i<150;++i) {
        if (test()) {
            std::printf("ok  %s\n",label);
            std::this_thread::sleep_for(240ms);
            return;
        }
        std::this_thread::sleep_for(20ms);
    }
    std::fprintf(stderr,"FAILED %s\n",label);
    std::exit(1);
}

static void move(int x,int y) {
    XTestFakeMotionEvent(display,DefaultScreen(display),x,y,0);
    XSync(display,false);
    std::this_thread::sleep_for(35ms);
}
static void button(bool down) {
    XTestFakeButtonEvent(display,1,down,0);
    XSync(display,false);
    std::this_thread::sleep_for(40ms);
}
static void click(int x,int y) {
    auto a=bounds();
    move(a.x+x,a.y+y);
    button(true);
    button(false);
}
static void drag(int x,int y,int dx,int dy) {
    auto a=bounds();
    move(a.x+x,a.y+y);
    button(true);
    for (int n=1;n<=5;n++) move(a.x+x+dx*n/5,a.y+y+dy*n/5);
    button(false);
}

int main() {
    if (!std::getenv("LEMON_TEST_XVFB")) return 2;
    display=XOpenDisplay(nullptr);
    if (!display) return 2;
    root=DefaultRootWindow(display);
    expect("launcher visible",[]{ app=findApp(root); return app && bounds().visible; });
    expect("desktop ID in WM_CLASS",[]{
        XClassHint hint{};
        if (!XGetClassHint(display,app,&hint)) return false;
        bool match=hint.res_class && std::strcmp(hint.res_class,"io.github.CocktailMC.Lemon")==0;
        XFree(hint.res_class);
        XFree(hint.res_name);
        return match;
    });
    expect("transparent Lemon taskbar icon",[]{
        Atom icon=XInternAtom(display,"_NET_WM_ICON",False), type;
        unsigned char* data=nullptr;
        int format;
        unsigned long count,more;
        XGetWindowProperty(display,app,icon,0,2+128*128,False,XA_CARDINAL,&type,&format,&count,&more,&data);
        auto words=reinterpret_cast<unsigned long*>(data);
        bool match=type==XA_CARDINAL && format==32 && count==2+128*128 &&
                   words[0]==128 && words[1]==128 && words[2]==0 &&
                   (words[2+64*128+64] & 0xfffffffful)==0xffffe41eul;
        XFree(data);
        return match;
    });
    expect("no window decorations",[]{
        Atom hint=XInternAtom(display,"_MOTIF_WM_HINTS",False), type;
        unsigned char* data=nullptr;
        int format;
        unsigned long count,more;
        XGetWindowProperty(display,app,hint,0,5,False,hint,&type,&format,&count,&more,&data);
        auto flags=reinterpret_cast<unsigned long*>(data);
        bool borderless=count>=3 && format==32 && (flags[0]&2) && !flags[2];
        XFree(data);
        return borderless;
    });
    auto normal=[]{auto a=bounds();return a.visible && a.w==1152 && a.h==720;};
    auto full=[]{auto a=bounds();return a.w==1440 && a.h==900;};
    expect("initial size",normal);
    auto initial=bounds();
    move(initial.x+1088,initial.y+34);
    expect("close hover",[]{return pixel(1077,24)==0xff4d0a;});
    click(653,35);
    expect("indicator follows settings tab",[]{return pixel(653,67)==0xffe41e && pixel(562,67)!=0xffe41e;});
    expect("instance settings selected",[]{return pixel(54,240)==0xffe41e;});
    click(125,302);
    expect("preferences selected",[]{return pixel(55,295)==0xffe41e;});
    expect("official source selected by default",[]{return pixel(940,293)==0xffe41e;});
    click(1061,305);
    move(initial.x+390, initial.y+130);
    expect("select BMCLAPI",[]{return pixel(1028,293)==0xffe41e && pixel(940,293)!=0xffe41e;});
    click(967,305);
    move(initial.x+390, initial.y+130);
    expect("switch back to official",[]{return pixel(940,293)==0xffe41e && pixel(1028,293)!=0xffe41e;});
    click(1061,305);
    move(initial.x+390, initial.y+130);
    expect("restore BMCLAPI selection",[]{return pixel(1028,293)==0xffe41e;});
    click(121,371);
    expect("about selected",[]{return pixel(55,374)==0xffe41e;});
    click(611,610);
    expect("Apache license page",[]{return pixel(356,174)==0xffe41e;});
    click(684,185);
    move(initial.x+390, initial.y+130);
    expect("project notices",[]{return pixel(613,174)==0xffe41e;});
    click(987,185);
    move(initial.x+390, initial.y+130);
    expect("font license",[]{return pixel(877,174)==0xffe41e;});
    click(78,123);
    expect("back to about",[]{return pixel(55,374)==0xffe41e;});
    auto launchPad=[] {return pixel(57,426)==0xffe41e && pixel(53,306)!=0xffe41e;};
    click(365,35);
    expect("horizontal return to launcher",launchPad);
    click(365,440);
    expect("directory page",[]{return pixel(53,306)==0xffe41e && pixel(90,366)==0xffe41e;});
    click(82,123);
    expect("back from directory",launchPad);
    click(435,443);
    auto config=[] {return pixel(53,306)==0xffe41e && pixel(1082,119)==0xffe41e && pixel(90,366)!=0xffe41e;};
    expect("launch settings page",config);
    click(747,35);
    expect("task center",[]{return pixel(677,177)==0xffe41e && pixel(53,306)!=0xffe41e;});
    click(79,123);
    expect("task center preserves current page",config);
    click(78,123);
    expect("back from launch settings",launchPad);
    // Reverse before a 310ms page transition can finish. The final click must
    // select both the displayed page and its hit regions.
    click(653,35);
    click(365,35);
    click(460,35);
    click(365,35);
    std::this_thread::sleep_for(450ms);
    expect("rapid tab reversals settle on launcher",[&]{
        return launchPad() && pixel(365,67)==0xffe41e;
    });
    drag(1088,34,-95,60);
    expect("cancel close by releasing outside",normal);
    click(1050,34);
    expect("maximize",full);
    click(1312,43);
    expect("restore",normal);
    click(1011,34);
    expect("minimize",[]{return !bounds().visible;});
    XMapRaised(display,app);
    XFlush(display);
    expect("unminimize",normal);
    click(284,34);
    click(284,34);
    expect("title double click",full);
    click(1312,43);
    expect("restore after title double click",normal);
    auto before=bounds();
    drag(284,34,40,35);
    expect("move by title",[before]{auto a=bounds();return a.x!=before.x && a.y!=before.y;});
    drag(1150,718,-80,-50);
    expect("resize by corner",[]{auto a=bounds();return a.w<1152 && a.h<720;});
    XResizeWindow(display,app,1152,720);
    XFlush(display);
    expect("reset geometry",normal);
    XResizeWindow(display,app,640,400);
    XFlush(display);
    expect("compact window",[]{auto a=bounds();return a.w==640 && a.h==400;});
    click(467,19);
    expect("account page at 640x400",[]{return pixel(38,170)==0xffe41e;});
    XResizeWindow(display,app,618,820);
    XFlush(display);
    expect("portrait layout",[]{auto a=bounds();return a.w==618 && a.h==820 && pixel(37,381)==0xffe41e;});
    XResizeWindow(display,app,540,338);
    XFlush(display);
    expect("minimum size",[]{auto a=bounds();return a.w==540 && a.h==338 && pixel(32,144)==0xffe41e;});
    click(520,16);
    expect("close with account page open",[]{return !findApp(root);});
    XCloseDisplay(display);
}
