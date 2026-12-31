#pragma once
// 窗口、主循环、自检脚本。游戏实现 App，引擎负责把它跑起来
#include "nav.h"
#include "render.h"

// 游戏要实现的几件事。位置都是米，x 向东、z 向南
struct App {
    virtual ~App() = default;
    virtual void place(float x, float z) = 0;                 // 把角色直接放到某处
    virtual void goTo(float x, float z) = 0;                  // 走去这里
    virtual void click(float u, float v, float aspect) = 0;   // 点了画面上的一点：u 向右、v 向下，都是 0 到 1
    virtual void hold(bool on) = 0;                           // 是不是按着鼠标一直跟着走
    virtual void face(float yaw) = 0;                         // 转到某个朝向
    virtual void step(double t, float dt, bool snap = false) = 0; // snap：直接到位，不要过渡（刚打开、截图时用）
    virtual bool moving() const = 0;
    virtual V3 at() const = 0;                                // 角色现在在哪
    virtual bool inSolid() const = 0;                         // 角色是不是卡在障碍里
    virtual View view() const = 0;
    virtual std::unique_ptr<App> copy() const { return nullptr; } // 抄一份自己，自检的 sharp 要拿去到处走；没有就用原来这个走，走完放回原处
    virtual const Nav *ground() const { return nullptr; }     // 走路用的寻路，自检的 near 要查它；没有就不用管
};

struct Args {
    bool full = false;       // --fullscreen
    std::string script;      // --script 文件：不开窗口，照脚本跑一遍
    std::string out = ".";   // --out 文件夹：截图存到哪
    bool keep = false;       // --keep：脚本里的 diff 都当 keep，用同一份脚本留底图
};

// 读命令行、启动 SDL、开窗口。跑脚本时不开窗口，回空的
SDL_Window *start(const char *title, int argc, char **argv, Args &args);
// 有脚本就跑脚本，回 0 或 1；没有就一直跑到关窗口
int run(App &app, Renderer &r, SDL_Window *win, const Args &args);
