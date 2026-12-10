// Unreal Engine 3 runtime reflection for RLCal: finds the global name and
// object tables in the running game, then reads class layouts (properties,
// offsets, functions) and object field values by name. Read-only.
#pragma once

#include <cstdint>
#include <functional>
#include <optional>
#include <string>
#include <vector>

namespace reflect {

// Is [addr, addr + n) committed, readable memory?
bool readable(uintptr_t addr, size_t n);

template <typename T>
std::optional<T> read(uintptr_t addr) {
    if (!readable(addr, sizeof(T))) return std::nullopt;
    return *reinterpret_cast<const T*>(addr);
}

struct Layout {
    // Global tables (TArray<T*>: data pointer, count, max).
    uintptr_t names = 0;    // address of the TArray<FNameEntry*>
    uintptr_t objects = 0;  // address of the TArray<UObject*>
    int name_str = -1;      // offset of the wide string in an FNameEntry
    // UObject fields.
    int obj_index = -1;     // ObjectInternalInteger
    int obj_name = -1;      // FName (int32 index)
    int obj_class = -1;     // UClass*
    int obj_outer = -1;     // UObject*
    // UField / UStruct / UProperty / UFunction fields (found by probing).
    int field_next = -1;
    int struct_super = -1;
    int struct_children = -1;
    int struct_script = -1;  // TArray<uint8> bytecode
    int prop_offset = -1;
    int prop_size = -1;      // ElementSize
    int prop_array_dim = -1;
    int func_flags = -1;
    bool ok() const { return names && objects && obj_name >= 0 && obj_class >= 0; }
};

class Reflector {
public:
    // Locate the tables and UObject basics. `known` is any live UObject
    // (e.g. the camera); `known_name_part` is a substring of its name.
    bool init(uintptr_t known, const std::string& known_name_part, std::string& log);

    // Probe UStruct/UProperty offsets using a known float field value on
    // `obj`: `prop_name` must be a float property whose value is `value`.
    bool probe_properties(uintptr_t obj, const std::string& prop_name, float value, std::string& log);

    const Layout& layout() const { return L; }

    std::string name(int32_t index) const;
    std::string obj_name(uintptr_t obj) const;
    std::string full_name(uintptr_t obj) const;  // Outer.Outer.Name
    uintptr_t obj_class(uintptr_t obj) const;
    std::string class_name(uintptr_t obj) const { return obj_name(obj_class(obj)); }
    int32_t object_count() const;
    uintptr_t object_at(int32_t i) const;
    bool is_object(uintptr_t p) const;

    // All objects whose full name contains `part`.
    std::vector<uintptr_t> find_objects(const std::string& part, size_t limit = 200) const;

    struct Prop {
        std::string name, type, owner;
        int offset = 0, size = 0, dim = 1;
        uintptr_t object = 0;
    };
    // Properties of a class and its supers (needs probe_properties).
    std::vector<Prop> properties(uintptr_t cls) const;
    // Children of a struct that are functions or states.
    std::vector<uintptr_t> children(uintptr_t strct) const;

    // Human-readable value of a property on an object.
    std::string value(uintptr_t obj, const Prop& p) const;

private:
    Layout L;
    int32_t name_count() const;
    uintptr_t name_entry(int32_t i) const;
};

}  // namespace reflect
