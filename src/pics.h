#pragma once
// 检查脚本用的看图工具：和底图比、并排比、量颜色。只读写 png，不碰显卡
#include <string>
#include <vector>

struct SDL_Surface;

// 画面的一块：从左上角 (u0, v0) 到右下角 (u1, v1)，都是占画面的几成
struct Area { float u0 = 0, v0 = 0, u1 = 1, v1 = 1; };

SDL_Surface *loadPic(const std::string &path); // 读成 RGBA；读不出来回空的
// 下面几个都打一行结果，图都在 dir 里、按名字找。回空的是没问题，否则是哪里不对
std::string comparePics(const std::string &dir, const std::string &name, float most); // 和 keep 里的底图比；most 不小于 0 时，变了超过百分之几就算错
std::string sheetPics(const std::string &dir, const std::string &name, const std::vector<std::string> &from); // 几张一样大的图拼成一张，左上角标 1、2、3
std::string colorPic(const std::string &dir, const std::string &name, Area a); // 平均颜色、蓝红比、明暗
std::string cropPic(const std::string &dir, const std::string &name, Area a, int &w, int &h); // 截图只留这一块；w、h 回裁完多大。这个不打字
