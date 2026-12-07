#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <vector>

struct Vec3 {
    double x, y, z;
};

static inline Vec3 sub3(const Vec3& first, const Vec3& second) {
    return {first.x - second.x, first.y - second.y, first.z - second.z};
}
static inline Vec3 cross3(const Vec3& first, const Vec3& second) {
    return {
        first.y * second.z - first.z * second.y,
        first.z * second.x - first.x * second.z,
        first.x * second.y - first.y * second.x
    };
}
static inline double dot3(const Vec3& first, const Vec3& second) {
    return first.x * second.x + first.y * second.y + first.z * second.z;
}

struct TriData {
    Vec3 p0, p1, p2;
    Vec3 bmin, bmax, centroid;
};

struct BvhNode {
    double min_xyz[3];
    double max_xyz[3];
    int32_t left;
    int32_t right;
    int32_t start;
    int32_t count;
};

static int32_t build_node(
    std::vector<BvhNode>& nodes,
    std::vector<int32_t>& indices,
    const std::vector<TriData>& tris,
    int32_t start,
    int32_t end
) {
    BvhNode node{};
    for (int axis = 0; axis < 3; ++axis) {
        node.min_xyz[axis] = 1e30;
        node.max_xyz[axis] = -1e30;
    }
    double cent_min[3] = {1e30, 1e30, 1e30};
    double cent_max[3] = {-1e30, -1e30, -1e30};

    for (int32_t slot = start; slot < end; ++slot) {
        const TriData& tri = tris[indices[slot]];
        const double tmin[3] = {tri.bmin.x, tri.bmin.y, tri.bmin.z};
        const double tmax[3] = {tri.bmax.x, tri.bmax.y, tri.bmax.z};
        const double cent[3] = {tri.centroid.x, tri.centroid.y, tri.centroid.z};
        for (int axis = 0; axis < 3; ++axis) {
            node.min_xyz[axis] = std::min(node.min_xyz[axis], tmin[axis]);
            node.max_xyz[axis] = std::max(node.max_xyz[axis], tmax[axis]);
            cent_min[axis] = std::min(cent_min[axis], cent[axis]);
            cent_max[axis] = std::max(cent_max[axis], cent[axis]);
        }
    }

    int32_t node_id = static_cast<int32_t>(nodes.size());
    node.start = start;
    node.count = end - start;
    node.left = -1;
    node.right = -1;
    nodes.push_back(node);

    if (node.count <= 4) {
        return node_id;
    }

    double ext[3] = {cent_max[0] - cent_min[0], cent_max[1] - cent_min[1], cent_max[2] - cent_min[2]};
    int axis = (ext[0] >= ext[1] && ext[0] >= ext[2]) ? 0 : (ext[1] >= ext[2] ? 1 : 2);
    if (ext[axis] <= 1e-12) {
        return node_id;
    }

    int32_t mid = start + node.count / 2;
    std::nth_element(
        indices.begin() + start,
        indices.begin() + mid,
        indices.begin() + end,
        [&](int32_t first_id, int32_t second_id) {
            const Vec3& c1 = tris[first_id].centroid;
            const Vec3& c2 = tris[second_id].centroid;
            double v1 = axis == 0 ? c1.x : (axis == 1 ? c1.y : c1.z);
            double v2 = axis == 0 ? c2.x : (axis == 1 ? c2.y : c2.z);
            return v1 < v2;
        }
    );

    int32_t left = build_node(nodes, indices, tris, start, mid);
    int32_t right = build_node(nodes, indices, tris, mid, end);
    nodes[node_id].left = left;
    nodes[node_id].right = right;
    nodes[node_id].count = 0;
    return node_id;
}

static inline bool hit_aabb(const Vec3& origin, const double inv_d[3], const BvhNode& node, double t_max) {
    double tmin = 1e-4;
    double tmax = t_max;
    const double orig[3] = {origin.x, origin.y, origin.z};
    for (int axis = 0; axis < 3; ++axis) {
        double t0 = (node.min_xyz[axis] - orig[axis]) * inv_d[axis];
        double t1 = (node.max_xyz[axis] - orig[axis]) * inv_d[axis];
        if (t0 > t1) std::swap(t0, t1);
        tmin = std::max(tmin, t0);
        tmax = std::min(tmax, t1);
        if (tmax < tmin) return false;
    }
    return true;
}

static inline bool hit_tri(const Vec3& origin, const Vec3& dir, const TriData& tri, double t_max) {
    Vec3 edge1 = sub3(tri.p1, tri.p0);
    Vec3 edge2 = sub3(tri.p2, tri.p0);
    Vec3 pvec = cross3(dir, edge2);
    double det = dot3(edge1, pvec);
    if (std::fabs(det) < 1e-12) return false;
    double inv_det = 1.0 / det;
    Vec3 tvec = sub3(origin, tri.p0);
    double bary_u = dot3(tvec, pvec) * inv_det;
    if (bary_u < 0.0 || bary_u > 1.0) return false;
    Vec3 qvec = cross3(tvec, edge1);
    double bary_v = dot3(dir, qvec) * inv_det;
    if (bary_v < 0.0 || bary_u + bary_v > 1.0) return false;
    double hit_t = dot3(edge2, qvec) * inv_det;
    return hit_t > 1e-4 && hit_t < t_max;
}

int main() {
    uint32_t tri_count = 0;
    uint32_t ray_count = 0;
    if (std::fread(&tri_count, sizeof(uint32_t), 1, stdin) != 1) return 1;
    if (std::fread(&ray_count, sizeof(uint32_t), 1, stdin) != 1) return 1;

    std::vector<double> tri_buf(static_cast<size_t>(tri_count) * 9);
    if (tri_count > 0 && std::fread(tri_buf.data(), sizeof(double), tri_buf.size(), stdin) != tri_buf.size()) return 1;

    std::vector<double> ray_buf(static_cast<size_t>(ray_count) * 6);
    if (ray_count > 0 && std::fread(ray_buf.data(), sizeof(double), ray_buf.size(), stdin) != ray_buf.size()) return 1;

    std::vector<TriData> tris(tri_count);
    std::vector<int32_t> indices(tri_count);
    for (uint32_t i = 0; i < tri_count; ++i) {
        const double* ptr = &tri_buf[static_cast<size_t>(i) * 9];
        TriData& tri = tris[i];
        tri.p0 = {ptr[0], ptr[1], ptr[2]};
        tri.p1 = {ptr[3], ptr[4], ptr[5]};
        tri.p2 = {ptr[6], ptr[7], ptr[8]};
        tri.bmin = {std::min({tri.p0.x, tri.p1.x, tri.p2.x}), std::min({tri.p0.y, tri.p1.y, tri.p2.y}), std::min({tri.p0.z, tri.p1.z, tri.p2.z})};
        tri.bmax = {std::max({tri.p0.x, tri.p1.x, tri.p2.x}), std::max({tri.p0.y, tri.p1.y, tri.p2.y}), std::max({tri.p0.z, tri.p1.z, tri.p2.z})};
        tri.centroid = {(tri.p0.x + tri.p1.x + tri.p2.x) / 3.0, (tri.p0.y + tri.p1.y + tri.p2.y) / 3.0, (tri.p0.z + tri.p1.z + tri.p2.z) / 3.0};
        indices[i] = static_cast<int32_t>(i);
    }

    std::vector<BvhNode> nodes;
    nodes.reserve(tri_count * 2 + 1);
    if (tri_count > 0) {
        build_node(nodes, indices, tris, 0, static_cast<int32_t>(tri_count));
    }

    std::vector<uint8_t> out_hits(ray_count, 0);
    for (uint32_t i = 0; i < ray_count; ++i) {
        if (nodes.empty()) break;
        const double* ptr = &ray_buf[static_cast<size_t>(i) * 6];
        Vec3 origin{ptr[0], ptr[1], ptr[2]};
        Vec3 dir{ptr[3], ptr[4], ptr[5]};
        double inv_d[3] = {
            std::fabs(dir.x) > 1e-12 ? 1.0 / dir.x : std::copysign(1e12, dir.x),
            std::fabs(dir.y) > 1e-12 ? 1.0 / dir.y : std::copysign(1e12, dir.y),
            std::fabs(dir.z) > 1e-12 ? 1.0 / dir.z : std::copysign(1e12, dir.z)
        };
        int32_t stack[64];
        int sp = 0;
        stack[sp++] = 0;
        bool hit = false;
        while (sp > 0) {
            const BvhNode& node = nodes[stack[--sp]];
            if (!hit_aabb(origin, inv_d, node, 4.0)) continue;
            if (node.count > 0) {
                for (int32_t slot = node.start; slot < node.start + node.count; ++slot) {
                    if (hit_tri(origin, dir, tris[indices[slot]], 4.0)) {
                        hit = true;
                        break;
                    }
                }
                if (hit) break;
            } else if (sp + 2 <= 64) {
                stack[sp++] = node.left;
                stack[sp++] = node.right;
            }
        }
        out_hits[i] = hit ? 1 : 0;
    }

    std::fwrite(out_hits.data(), sizeof(uint8_t), out_hits.size(), stdout);
    return 0;
}
