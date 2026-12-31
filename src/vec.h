#pragma once
// 小数学库。矩阵按列存，和网页版（three.js）、着色器一致
#include <algorithm>
#include <cmath>

constexpr float PI = 3.14159265358979f;

struct V3 { float x = 0, y = 0, z = 0; };
inline V3 operator+(V3 a, V3 b) { return {a.x + b.x, a.y + b.y, a.z + b.z}; }
inline V3 operator-(V3 a, V3 b) { return {a.x - b.x, a.y - b.y, a.z - b.z}; }
inline V3 operator*(V3 a, float s) { return {a.x * s, a.y * s, a.z * s}; }
inline float dot(V3 a, V3 b) { return a.x * b.x + a.y * b.y + a.z * b.z; }
inline V3 cross(V3 a, V3 b) { return {a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x}; }
inline float length(V3 a) { return std::sqrt(dot(a, a)); }
inline V3 normalize(V3 a) { float l = length(a); return l > 0 ? a * (1 / l) : a; }

struct V4 { float x = 0, y = 0, z = 0, w = 0; };
inline V4 v4(V3 a, float w = 0) { return {a.x, a.y, a.z, w}; }

inline float smoothstep(float a, float b, float x) { x = std::clamp((x - a) / (b - a), 0.f, 1.f); return x * x * (3 - 2 * x); }

struct Quat { float x = 0, y = 0, z = 0, w = 1; };
inline Quat operator*(Quat a, Quat b) {
    return {a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y, a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
            a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w, a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z};
}
inline Quat axisAngle(V3 a, float r) { float s = std::sin(r / 2); return {a.x * s, a.y * s, a.z * s, std::cos(r / 2)}; }

struct Mat {
    float m[16] = {1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1};
    float &at(int row, int col) { return m[col * 4 + row]; }
    float at(int row, int col) const { return m[col * 4 + row]; }
};
inline Mat operator*(const Mat &a, const Mat &b) {
    Mat r;
    for (int c = 0; c < 4; c++) for (int i = 0; i < 4; i++) {
        float s = 0;
        for (int k = 0; k < 4; k++) s += a.at(i, k) * b.at(k, c);
        r.at(i, c) = s;
    }
    return r;
}
inline V4 mul(const Mat &a, V3 p, float w = 1) {
    return {a.m[0] * p.x + a.m[4] * p.y + a.m[8] * p.z + a.m[12] * w, a.m[1] * p.x + a.m[5] * p.y + a.m[9] * p.z + a.m[13] * w,
            a.m[2] * p.x + a.m[6] * p.y + a.m[10] * p.z + a.m[14] * w, a.m[3] * p.x + a.m[7] * p.y + a.m[11] * p.z + a.m[15] * w};
}
inline V3 point(const Mat &a, V3 p) { V4 r = mul(a, p); return {r.x, r.y, r.z}; }

inline Mat compose(V3 t, Quat q, V3 s = {1, 1, 1}) {
    float x = q.x, y = q.y, z = q.z, w = q.w;
    Mat r;
    float c[3][3] = {{1 - 2 * (y * y + z * z), 2 * (x * y + w * z), 2 * (x * z - w * y)},
                     {2 * (x * y - w * z), 1 - 2 * (x * x + z * z), 2 * (y * z + w * x)},
                     {2 * (x * z + w * y), 2 * (y * z - w * x), 1 - 2 * (x * x + y * y)}};
    float k[3] = {s.x, s.y, s.z};
    for (int i = 0; i < 3; i++) for (int j = 0; j < 3; j++) r.at(j, i) = c[i][j] * k[i];
    r.m[12] = t.x; r.m[13] = t.y; r.m[14] = t.z;
    return r;
}
// 先绕 z、再绕 y、最后绕 x（three.js 默认的 XYZ 顺序）
inline Quat euler(float x, float y, float z) { return axisAngle({1, 0, 0}, x) * axisAngle({0, 1, 0}, y) * axisAngle({0, 0, 1}, z); }

inline Mat lookAt(V3 eye, V3 to) { // 看向 to 的视图矩阵，上方是 +y
    V3 z = normalize(eye - to), x = normalize(cross({0, 1, 0}, z)), y = cross(z, x);
    Mat r;
    V3 R[3] = {x, y, z};
    for (int i = 0; i < 3; i++) { r.at(i, 0) = R[i].x; r.at(i, 1) = R[i].y; r.at(i, 2) = R[i].z; r.at(i, 3) = -dot(R[i], eye); }
    return r;
}
// 深度都是 0 到 1
inline Mat perspective(float fovY, float aspect, float n, float f) {
    Mat r;
    float t = 1 / std::tan(fovY / 2);
    r.at(0, 0) = t / aspect; r.at(1, 1) = t; r.at(2, 2) = -f / (f - n); r.at(2, 3) = -f * n / (f - n); r.at(3, 2) = -1; r.at(3, 3) = 0;
    return r;
}
inline Mat ortho(float l, float r_, float b, float t, float n, float f) {
    Mat r;
    r.at(0, 0) = 2 / (r_ - l); r.at(1, 1) = 2 / (t - b); r.at(2, 2) = -1 / (f - n);
    r.at(0, 3) = -(r_ + l) / (r_ - l); r.at(1, 3) = -(t + b) / (t - b); r.at(2, 3) = -n / (f - n);
    return r;
}

inline float toLinear(float c) { return c <= .04045f ? c / 12.92f : std::pow((c + .055f) / 1.055f, 2.4f); }
inline V3 hex(unsigned h) { return {toLinear((h >> 16 & 255) / 255.f), toLinear((h >> 8 & 255) / 255.f), toLinear((h & 255) / 255.f)}; } // 0xrrggbb → 线性颜色
