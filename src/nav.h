#pragma once
// 寻路：把场景里能走的地方切成小格，找一条绕开障碍的路。不碰显卡
#include "scene.h"

struct Circle { float x, z, r; };

// 查某一点得到的回答，和 route 用的是同一份格子
struct Near {
    enum Why { OPEN, CUT_OFF, INSIDE, TOO_CLOSE, OUTSIDE } why; // 能走；能走但从角色这里过不去；在障碍里；紧挨着障碍；在能走的范围外面
    bool any;                                                  // 有没有走得到的地方
    V3 spot;                                                   // 最近的、走得到的地方；能走时就是这一点自己
    struct Block { bool round; Rect box; float dist; V3 to; }; // round：圆的，box 是它的外框；dist：离边上多远，在里面是 0；to：朝哪个方向
    std::vector<Block> blocks;                                 // 附近的障碍，从近到远
};

// 看得见的东西和走得到的地方对不对得上
struct Scan {
    struct Spot { V3 at; float size; const Origin *from; }; // 中心、多少平方米、是谁做的（没有记就是空的）
    std::vector<Spot> through; // 看着挡路，其实能穿过去
    std::vector<Spot> bare;    // 走不进去，可是那里什么都看不见
    std::vector<Spot> cut;     // 能走，可是从角色这里过不去
};

struct Nav {
    // more：场景包的矩形之外，另外算作障碍的圆
    void build(const Scene &scene, std::vector<Circle> more = {});
    void fresh() const { if (scene && seen != scene->walls) map(); } // 障碍变过就重算格子。下面几个用格子的会自己调
    bool inSolid(float x, float z, float margin = 0) const;
    bool canWalk(float x, float z) const;
    // 从 (x, z) 到 (tx, tz) 要经过的拐点，最后一个是终点；走不到就去离它最近、走得到的地方。
    // 已经在终点脚下、或者根本没有能走的地方，就回空的
    std::vector<V3> route(float x, float z, float tx, float tz) const;
    // (x, z) 能不能走、周围 reach 米内有哪些障碍；from 是角色站的地方，用来判断走不走得到
    Near look(float x, float z, float reach, V3 from) const;
    // 把整个场景查一遍；三张单子都从大到小。tall：角色多高，比它高的东西从头顶过，不算挡路
    Scan scan(V3 from, float tall) const;

    std::vector<Circle> circles; // 游戏另外加的圆障碍

private:
    const Scene *scene = nullptr;
    // 格子：0 走不了，其他是第几片连通的地方。脚本里挪了东西，障碍会变，下次要用时再重算
    mutable int gw = 0, gh = 0, seen = 0;
    mutable float gx = 0, gz = 0;
    mutable std::vector<int> area;
    void map() const;
    int cell(float px, float pz) const;
    V3 middle(int c) const;
    bool clear(V3 a, V3 b) const;                  // 两点之间能不能直走
    int nearest(float px, float pz, int in) const; // 最近的能走的格子；in 不为 0 时只在这一片里找
    int stand(float px, float pz) const;           // 站在这里算哪一格；不在能走的格子里就算最近的那格，一格都没有回 -1
};
