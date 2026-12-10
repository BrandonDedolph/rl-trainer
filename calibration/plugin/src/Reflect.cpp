#include "Reflect.h"

#include <windows.h>

#include <algorithm>
#include <cstring>
#include <set>
#include <cmath>
#include <sstream>

namespace reflect {

namespace {

constexpr DWORD kReadable = PAGE_READONLY | PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READ |
                            PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;

struct Region {
    uintptr_t base = 0, end = 0;
    bool ok = false;
};
thread_local Region g_last;

std::string hex(uintptr_t v) {
    char b[32];
    std::snprintf(b, sizeof b, "0x%llx", static_cast<unsigned long long>(v));
    return b;
}

// Wide (UTF-16) or narrow string at p, ASCII only.
std::string read_str(uintptr_t p, bool wide, size_t max = 256) {
    std::string s;
    for (size_t i = 0; i < max; ++i) {
        uintptr_t a = p + i * (wide ? 2 : 1);
        if (!readable(a, wide ? 2 : 1)) break;
        unsigned c = wide ? *reinterpret_cast<const uint16_t*>(a) : *reinterpret_cast<const uint8_t*>(a);
        if (c == 0) break;
        if (c < 32 || c > 126) return "";
        s.push_back(static_cast<char>(c));
    }
    return s;
}

struct TArr {
    uintptr_t data;
    int32_t count, max;
};

std::optional<TArr> read_tarray(uintptr_t at) {
    auto d = read<uintptr_t>(at);
    auto c = read<int32_t>(at + 8);
    auto m = read<int32_t>(at + 12);
    if (!d || !c || !m) return std::nullopt;
    return TArr{*d, *c, *m};
}

}  // namespace

bool readable(uintptr_t addr, size_t n) {
    if (addr < 0x10000 || addr + n < addr) return false;
    uintptr_t a = addr, end = addr + n;
    while (a < end) {
        if (!(g_last.base <= a && a < g_last.end)) {
            MEMORY_BASIC_INFORMATION mbi;
            if (!VirtualQuery(reinterpret_cast<void*>(a), &mbi, sizeof mbi)) return false;
            g_last.base = reinterpret_cast<uintptr_t>(mbi.BaseAddress);
            g_last.end = g_last.base + mbi.RegionSize;
            g_last.ok = mbi.State == MEM_COMMIT && (mbi.Protect & kReadable) &&
                        !(mbi.Protect & (PAGE_GUARD | PAGE_NOACCESS));
        }
        if (!g_last.ok) return false;
        a = g_last.end;
    }
    return true;
}

int32_t Reflector::name_count() const {
    auto t = read_tarray(L.names);
    return t ? t->count : 0;
}

uintptr_t Reflector::name_entry(int32_t i) const {
    auto t = read_tarray(L.names);
    if (!t || i < 0 || i >= t->count) return 0;
    return read<uintptr_t>(t->data + 8ull * i).value_or(0);
}

std::string Reflector::name(int32_t i) const {
    uintptr_t e = name_entry(i);
    return e ? read_str(e + L.name_str, true) : "";
}

int32_t Reflector::object_count() const {
    auto t = read_tarray(L.objects);
    return t ? t->count : 0;
}

uintptr_t Reflector::object_at(int32_t i) const {
    auto t = read_tarray(L.objects);
    if (!t || i < 0 || i >= t->count) return 0;
    return read<uintptr_t>(t->data + 8ull * i).value_or(0);
}

bool Reflector::is_object(uintptr_t p) const {
    if (!readable(p, 0x60)) return false;
    auto idx = read<int32_t>(p + L.obj_index);
    return idx && object_at(*idx) == p;
}

std::string Reflector::obj_name(uintptr_t obj) const {
    if (!obj) return "None";
    auto i = read<int32_t>(obj + L.obj_name);
    auto n = read<int32_t>(obj + L.obj_name + 4);  // FName number suffix
    if (!i) return "?";
    std::string s = name(*i);
    if (n && *n > 0) s += "_" + std::to_string(*n - 1);
    return s;
}

std::string Reflector::full_name(uintptr_t obj) const {
    std::string s = obj_name(obj);
    uintptr_t o = obj;
    for (int depth = 0; depth < 8 && L.obj_outer >= 0; ++depth) {
        o = read<uintptr_t>(o + L.obj_outer).value_or(0);
        if (!o || !is_object(o)) break;
        s = obj_name(o) + "." + s;
    }
    return s;
}

uintptr_t Reflector::obj_class(uintptr_t obj) const {
    return obj ? read<uintptr_t>(obj + L.obj_class).value_or(0) : 0;
}

bool Reflector::init(uintptr_t known, const std::string& part, std::string& log) {
    std::ostringstream o;
    auto base = reinterpret_cast<uintptr_t>(GetModuleHandleW(nullptr));
    auto dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(base);
    auto nt = reinterpret_cast<const IMAGE_NT_HEADERS64*>(base + dos->e_lfanew);
    auto sec = IMAGE_FIRST_SECTION(nt);
    o << "module base " << hex(base) << ", " << nt->FileHeader.NumberOfSections << " sections\n";

    for (int s = 0; s < nt->FileHeader.NumberOfSections && !(L.names && L.objects); ++s) {
        const auto& h = sec[s];
        if (!(h.Characteristics & IMAGE_SCN_MEM_WRITE)) continue;
        uintptr_t start = base + h.VirtualAddress, end = start + h.Misc.VirtualSize;
        o << "scan section " << std::string(reinterpret_cast<const char*>(h.Name), 8).c_str() << " "
          << hex(start) << "+" << hex(h.Misc.VirtualSize) << "\n";
        for (uintptr_t p = start; p + 16 <= end; p += 8) {
            if (!readable(p, 16)) { p = (p | 0xfff); continue; }
            TArr t = *reinterpret_cast<const TArr*>(p);
            if (t.count < 1000 || t.count > 10'000'000 || t.max < t.count || t.max > 20'000'000) continue;
            if (!readable(t.data, 8ull * std::min(t.count, 4096))) continue;
            auto at = [&](int i) { return *reinterpret_cast<const uintptr_t*>(t.data + 8ull * i); };
            // Names: entry 0 = "None", entry 1 = "ByteProperty".
            if (!L.names && readable(at(0), 0x40) && readable(at(1), 0x40)) {
                for (int off = 0; off <= 0x30; off += 2) {
                    if (read_str(at(0) + off, true, 8) == "None" &&
                        read_str(at(1) + off, true, 16) == "ByteProperty") {
                        L.names = p;
                        L.name_str = off;
                        o << "names at " << hex(p) << " count " << t.count << " str@+" << hex(off) << "\n";
                        break;
                    }
                }
            }
            // Objects: object k stores k at a fixed offset. (Name entries do
            // too, so skip the name table.)
            if (!L.objects && p != L.names && !(readable(at(0), 0x40) && read_str(at(0) + 0x18, true, 8) == "None")) {
                const int samples[] = {1, 2, 3, 100, 1000};
                for (int off = 0; off <= 0x80 && !L.objects; off += 4) {
                    bool all = true;
                    for (int k : samples) {
                        uintptr_t ob = at(k);
                        if (!readable(ob, 0x90) || *reinterpret_cast<const int32_t*>(ob + off) != k) { all = false; break; }
                    }
                    if (all) {
                        L.objects = p;
                        L.obj_index = off;
                        o << "objects at " << hex(p) << " count " << t.count << " index@+" << hex(off) << "\n";
                    }
                }
            }
        }
    }
    if (!L.names || !L.objects) { o << "tables not found\n"; log = o.str(); return false; }

    // Name: an int32 on the known object naming it.
    for (int off = 0; off <= 0x80; off += 4) {
        auto i = read<int32_t>(known + off);
        if (!i || *i <= 0 || *i >= name_count()) continue;
        if (name(*i).find(part) != std::string::npos) { L.obj_name = off; break; }
    }
    // Class: Class.Class == Class and its name is "Class".
    for (int off = 0; off <= 0x80 && L.obj_name >= 0; off += 8) {
        if (off == L.obj_name) continue;
        auto c = read<uintptr_t>(known + off);
        if (!c || !readable(*c, 0x80)) continue;
        auto cc = read<uintptr_t>(*c + off);
        if (!cc || !readable(*cc, 0x80)) continue;
        auto ccc = read<uintptr_t>(*cc + off);
        auto ni = read<int32_t>(*cc + L.obj_name);
        if (ccc && *ccc == *cc && ni && name(*ni) == "Class") { L.obj_class = off; break; }
    }
    // Outer: the object pointer just before Name, in UE3.
    if (L.obj_name >= 8) {
        auto p = read<uintptr_t>(known + L.obj_name - 8);
        if (p && is_object(*p)) L.obj_outer = L.obj_name - 8;
    }
    o << "UObject: index@+" << hex(L.obj_index) << " name@+" << hex(L.obj_name) << " class@+"
      << hex(L.obj_class) << " outer@+" << hex(L.obj_outer) << "\n";
    o << "known object: " << full_name(known) << " class " << class_name(known) << "\n";
    log = o.str();
    return L.ok();
}

bool Reflector::probe_properties(uintptr_t obj, const std::string& prop_name, float value, std::string& log) {
    std::ostringstream o;
    auto is_field_type = [&](uintptr_t p) {
        if (!is_object(p)) return false;
        std::string c = class_name(p);
        return c.size() > 8 && c.compare(c.size() - 8, 8, "Property") == 0 || c == "Function" ||
               c == "State" || c == "Const" || c == "Enum" || c == "ScriptStruct";
    };
    uintptr_t cls = obj_class(obj);

    // Super: a Class pointer in the class object, not the class itself.
    std::vector<int> supers, kids;
    for (int off = 0x40; off < 0x200; off += 8) {
        auto p = read<uintptr_t>(cls + off);
        if (!p || !*p || *p == cls) continue;
        if (is_object(*p) && class_name(*p) == "Class") supers.push_back(off);
        if (is_field_type(*p)) kids.push_back(off);
    }
    o << "class " << full_name(cls) << ": super candidates";
    for (int s : supers) o << " +" << hex(s) << "(" << obj_name(read<uintptr_t>(cls + s).value_or(0)) << ")";
    o << "; children candidates";
    for (int k : kids) o << " +" << hex(k) << "(" << obj_name(read<uintptr_t>(cls + k).value_or(0)) << ")";
    o << "\n";

    for (int so : supers) {
        // The class chain via this super offset must end within 32 steps.
        std::vector<uintptr_t> chain;
        for (uintptr_t c = cls; c && chain.size() < 32; c = read<uintptr_t>(c + so).value_or(0)) {
            if (!is_object(c) || class_name(c) != "Class") break;
            chain.push_back(c);
        }
        for (int ko : kids) {
            for (int no = 0x40; no < 0x100; no += 8) {
                for (uintptr_t c : chain) {
                    int steps = 0;
                    for (uintptr_t f = read<uintptr_t>(c + ko).value_or(0); f && steps < 4000;
                         f = read<uintptr_t>(f + no).value_or(0), ++steps) {
                        if (!is_object(f)) break;
                        if (obj_name(f) != prop_name) continue;
                        // Found the property: find which int32 is its byte offset.
                        for (int po = 0x60; po < 0x100; po += 4) {
                            auto off = read<int32_t>(f + po);
                            if (!off || *off <= 0 || *off > 0x4000) continue;
                            auto v = read<float>(obj + *off);
                            if (v && *v == value) {
                                // The real super is the candidate whose chain reaches Object.
                                L.struct_super = so;
                                for (int cand : supers) {
                                    uintptr_t c2 = cls;
                                    for (int k = 0; k < 32 && c2; ++k) {
                                        if (obj_name(c2) == "Object") { L.struct_super = cand; break; }
                                        c2 = read<uintptr_t>(c2 + cand).value_or(0);
                                        if (!c2 || !is_object(c2) || class_name(c2) != "Class") break;
                                    }
                                    if (L.struct_super == cand && cand != so) break;
                                }
                                L.struct_children = ko;
                                L.field_next = no;
                                L.prop_offset = po;
                                // ArrayDim (1) then ElementSize (4), just before.
                                for (int q = 0x60; q < po; q += 4) {
                                    if (read<int32_t>(f + q).value_or(0) == 1 && read<int32_t>(f + q + 4).value_or(0) == 4) {
                                        L.prop_array_dim = q;
                                        L.prop_size = q + 4;
                                        break;
                                    }
                                }
                                o << "found " << prop_name << " in " << obj_name(c) << ": super@+" << hex(so)
                                  << " children@+" << hex(ko) << " next@+" << hex(no) << " prop.offset@+" << hex(po)
                                  << " (=" << hex(*off) << ") dim@+" << hex(L.prop_array_dim) << " size@+"
                                  << hex(L.prop_size) << "\n";
                                log = o.str();
                                return true;
                            }
                        }
                    }
                }
            }
        }
    }
    o << "property probe failed\n";
    log = o.str();
    return false;
}

std::vector<uintptr_t> Reflector::find_objects(const std::string& part, size_t limit) const {
    std::vector<uintptr_t> out;
    int32_t n = object_count();
    for (int32_t i = 0; i < n && out.size() < limit; ++i) {
        uintptr_t ob = object_at(i);
        if (!ob || !readable(ob, 0x60)) continue;
        if (full_name(ob).find(part) != std::string::npos) out.push_back(ob);
    }
    return out;
}

std::vector<uintptr_t> Reflector::children(uintptr_t strct) const {
    std::vector<uintptr_t> out;
    if (L.struct_children < 0) return out;
    int steps = 0;
    for (uintptr_t f = read<uintptr_t>(strct + L.struct_children).value_or(0); f && steps < 4000;
         f = read<uintptr_t>(f + L.field_next).value_or(0), ++steps) {
        if (!is_object(f)) break;
        out.push_back(f);
    }
    return out;
}

std::vector<Reflector::Prop> Reflector::properties(uintptr_t cls) const {
    std::vector<Prop> out;
    if (L.prop_offset < 0) return out;
    std::set<uintptr_t> seen;
    for (uintptr_t c = cls; c && is_object(c) && !seen.count(c);
         c = read<uintptr_t>(c + L.struct_super).value_or(0)) {
        seen.insert(c);
        for (uintptr_t f : children(c)) {
            std::string t = class_name(f);
            if (t.size() < 8 || t.compare(t.size() - 8, 8, "Property") != 0) continue;
            Prop p;
            p.name = obj_name(f);
            p.type = t;
            p.owner = obj_name(c);
            p.offset = read<int32_t>(f + L.prop_offset).value_or(-1);
            p.size = L.prop_size >= 0 ? read<int32_t>(f + L.prop_size).value_or(0) : 0;
            p.dim = L.prop_array_dim >= 0 ? read<int32_t>(f + L.prop_array_dim).value_or(1) : 1;
            p.object = f;
            out.push_back(p);
        }
    }
    std::sort(out.begin(), out.end(), [](const Prop& a, const Prop& b) { return a.offset < b.offset; });
    return out;
}

std::string Reflector::value(uintptr_t obj, const Prop& p) const {
    uintptr_t a = obj + p.offset;
    std::ostringstream o;
    auto f32 = [&](uintptr_t x) { return read<float>(x).value_or(NAN); };
    if (p.type == "FloatProperty") { o << f32(a); }
    else if (p.type == "IntProperty") { o << read<int32_t>(a).value_or(0); }
    else if (p.type == "ByteProperty") { o << int(read<uint8_t>(a).value_or(0)); }
    else if (p.type == "BoolProperty") {
        // BitMask follows Offset in UBoolProperty.
        uint32_t mask = read<uint32_t>(p.object + L.prop_offset + 4 + 4 * 0).value_or(0);
        uint32_t word = read<uint32_t>(a).value_or(0);
        o << ((mask && (word & mask)) ? "true" : "false") << " (word " << hex(word) << ")";
    }
    else if (p.type == "NameProperty") { o << name(read<int32_t>(a).value_or(0)); }
    else if (p.type == "ObjectProperty" || p.type == "ClassProperty" || p.type == "ComponentProperty" ||
             p.type == "InterfaceProperty") {
        uintptr_t v = read<uintptr_t>(a).value_or(0);
        o << (v && is_object(v) ? full_name(v) + " [" + class_name(v) + "]" : (v ? hex(v) : "None"));
    }
    else if (p.type == "StrProperty") {
        auto t = read_tarray(a);
        o << '"' << (t && t->data ? read_str(t->data, true, 200) : "") << '"';
    }
    else if (p.type == "ArrayProperty") {
        auto t = read_tarray(a);
        o << "[" << (t ? t->count : 0) << " items @ " << hex(t ? t->data : 0) << "]";
    }
    else if (p.type == "StructProperty") {
        int n = std::min(p.size * std::max(p.dim, 1), 64) / 4;
        o << "{";
        for (int i = 0; i < n; ++i) {
            float f = f32(a + 4 * i);
            int32_t v = read<int32_t>(a + 4 * i).value_or(0);
            // Small ints (rotators, flags) read as denormal floats: show the int.
            if (std::isnan(f) || (f != 0 && std::fabs(f) < 1e-30f)) o << (i ? " " : "") << "i" << v;
            else o << (i ? " " : "") << f;
        }
        o << "}";
    }
    else { o << "(" << p.size << " bytes)"; }
    if (p.dim > 1 && p.type != "StructProperty") o << " [dim " << p.dim << "]";
    return o.str();
}

}  // namespace reflect
