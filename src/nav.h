#pragma once
// 寻路：把场景里能走的地方切成小格，找一条绕开障碍的路。不碰显卡
#include "scene.h"

struct Circle { float x, z, r; };

struct Nav {
    // more：场景包的矩形之外，另外算作障碍的圆
    void build(const Scene &scene, std::vector<Circle> more = {});
    bool inSolid(float x, float z, float margin = 0) const;
    bool canWalk(float x, float z) const;
    // 从 (x, z) 到 (tx, tz) 要经过的拐点，最后一个是终点；走不到就去离它最近、走得到的地方。
    // 已经在终点脚下、或者根本没有能走的地方，就回空的
    std::vector<V3> route(float x, float z, float tx, float tz) const;

private:
    const Scene *scene = nullptr;
    std::vector<Circle> circles;
    // 格子：0 走不了，其他是第几片连通的地方
    int gw = 0, gh = 0;
    float gx = 0, gz = 0;
    std::vector<int> area;
    int cell(float px, float pz) const;
    V3 middle(int c) const;
    bool clear(V3 a, V3 b) const;                  // 两点之间能不能直走
    int nearest(float px, float pz, int in) const; // 最近的能走的格子；in 不为 0 时只在这一片里找
};
