// C++ half of the cxx bridge: walks RTLIL into the shared structs of src/lib.rs and registers the
// `synth_atf15xx` pass, whose body is Rust (`synth_and_fit`). Everything CPLD-specific stays in
// Rust; this file only knows Yosys.
//
// read_design() mirrors backends/json/json.cc (Yosys 0.71) exactly: design->sort(), per-module
// SigMap, bit ids from 2 in the order ports -> cell connections -> wires, constants "0" "1" "x"
// "z", and write_parameter_value's encoding with -compat-int. `synth_atf15xx -check-json`
// compares the result with the JSON backend's output.
#include "atf15xx-yosys/src/plugin/rtlil.h"
#include "atf15xx-yosys/src/plugin.rs.h"
#include "kernel/sigtools.h"
#include <fstream>
#include <set>
#include <sstream>

USING_YOSYS_NAMESPACE

namespace atf15xx {

namespace {

// Names: Yosys 0.71 interns them as fragments in the design (`twines()`), older versions as plain
// IdStrings (ATF15XX_TWINES comes from build.rs, which looks at the headers).
#ifdef ATF15XX_TWINES
std::string uname(Design *d, IdString id) { return d->twines().unescaped_str(id); }
std::string id_str(Design &d, IdString id) { return d.twines().str(id); }
IdString id_add(Design &d, const std::string &s) { return d.twines().add(s); }
#else
std::string uname(Design *, IdString id) { return RTLIL::unescape_id(id); }
std::string id_str(Design &, IdString id) { return id.str(); }
IdString id_add(Design &, const std::string &s) { return IdString(s); }
#endif

Kv kv(Design *d, IdString key, const Const &v) {
    Kv r;
    r.key = uname(d, key);
    r.int_val = 0;
    if ((v.flags & RTLIL::ConstFlags::CONST_FLAG_STRING) != 0) {
        std::string str = v.decode_string();
        int state = 0;
        for (char c : str) {
            if (state == 0) {
                if (c == '0' || c == '1' || c == 'x' || c == 'z')
                    state = 0;
                else if (c == ' ')
                    state = 1;
                else
                    state = 2;
            } else if (state == 1 && c != ' ')
                state = 2;
        }
        if (state < 2) str += " ";
        r.kind = 0;
        r.text = str;
    } else if (GetSize(v) <= 32 && v.is_fully_def()) {
        if ((v.flags & RTLIL::ConstFlags::CONST_FLAG_SIGNED) != 0) {
            r.kind = 1;
            r.int_val = v.as_int();
        } else {
            r.kind = 2;
            r.int_val = (int64_t)(uint32_t)v.as_int();
        }
    } else {
        r.kind = 3;
        r.text = v.as_string();
    }
    return r;
}

rust::Vec<Kv> kvs(Design *d, const dict<IdString, Const> &m) {
    rust::Vec<Kv> out;
    for (auto &it : m) out.push_back(kv(d, it.first, it.second));
    return out;
}

struct Bits {
    SigMap sigmap;
    dict<SigBit, int64_t> ids;
    int64_t next = 2;
    rust::Vec<int64_t> get(const SigSpec &sig) {
        rust::Vec<int64_t> out;
        for (auto bit : sigmap(sig)) {
            auto it = ids.find(bit);
            if (it == ids.end()) {
                int64_t v;
                if (bit.wire == nullptr)
                    v = bit == State::S0 ? -1 : bit == State::S1 ? -2 : bit == State::Sz ? -4 : -3;
                else
                    v = next++;
                ids[bit] = v;
                out.push_back(v);
            } else
                out.push_back(it->second);
        }
        return out;
    }
};

} // namespace

rust::Vec<ModuleRec> read_design(Design &design) {
    Design *d = &design;
    d->sort();
    rust::Vec<ModuleRec> mods;
    for (auto module : d->modules()) {
        if (module->has_processes())
            log_error("Module %s contains processes (run `proc` first).\n", uname(d, module->name).c_str());
        ModuleRec m;
        m.name = uname(d, module->name);
        m.attrs = kvs(d, module->attributes);
        Bits bits;
        bits.sigmap.set(module);
        for (auto n : module->ports) {
            Wire *w = module->wire(n);
            PortRec p;
            p.name = uname(d, n);
            p.dir = w->port_input ? (w->port_output ? "inout" : "input") : "output";
            p.offset = w->start_offset;
            p.upto = w->upto;
            p.signed_ = w->is_signed;
            p.bits = bits.get(w);
            m.ports.push_back(std::move(p));
        }
        for (auto c : module->cells()) {
            if (c->type == ID($scopeinfo)) continue;
            CellRec r;
            r.name = uname(d, c->name);
            r.public_name = c->name.isPublic();
            r.ty = uname(d, c->type);
            r.params = kvs(d, c->parameters);
            r.attrs = kvs(d, c->attributes);
            r.known = c->known();
            for (auto &conn : c->connections()) {
                Conn k;
                k.port = uname(d, conn.first);
                k.dir = c->input(conn.first) ? (c->output(conn.first) ? "inout" : "input") : "output";
                k.bits = bits.get(conn.second);
                r.conns.push_back(std::move(k));
            }
            m.cells.push_back(std::move(r));
        }
        for (auto w : module->wires()) {
            WireRec r;
            r.name = uname(d, w->name);
            r.public_name = w->name.isPublic();
            r.bits = bits.get(w);
            r.offset = w->start_offset;
            r.upto = w->upto;
            r.signed_ = w->is_signed;
            r.attrs = kvs(d, w->attributes);
            m.wires.push_back(std::move(r));
        }
        mods.push_back(std::move(m));
    }
    return mods;
}

rust::String json_text(Design &design) {
    std::stringstream json;
    std::vector<std::string> args = {"json", "-compat-int"};
    Backend::backend_call(&design, &json, "<memory>", args);
    return rust::String(json.str());
}

void run_pass(Design &design, rust::Str command) { Pass::call(&design, std::string(command)); }

size_t canonical_names(Design &design) {
    // the files named by `src` attributes ("file:line.col-line.col", several joined by '|')
    std::set<std::string> files;
    auto note = [&](const std::string &src) {
        size_t a = 0;
        while (a < src.size()) {
            size_t b = src.find('|', a);
            if (b == std::string::npos) b = src.size();
            std::string one = src.substr(a, b - a);
            size_t colon = one.rfind(':');
            if (colon != std::string::npos && colon > 0) files.insert(one.substr(0, colon));
            a = b + 1;
        }
    };
    for (auto m : design.modules()) {
        note(m->get_src_attribute());
        for (auto w : m->wires()) note(w->get_src_attribute());
        for (auto c : m->cells()) note(c->get_src_attribute());
        for (auto &it : m->processes) note(it.second->get_src_attribute());
    }
    if (files.empty()) return 0;
    // their common directory, with its trailing '/'
    std::string dir = *files.begin();
    for (auto &f : files) {
        size_t k = 0;
        while (k < dir.size() && k < f.size() && dir[k] == f[k]) k++;
        dir.resize(k);
    }
    size_t slash = dir.rfind('/');
    if (slash == std::string::npos) return 0;
    dir.resize(slash + 1);
    auto fix = [&](std::string s) {
        for (size_t p = s.find(dir); p != std::string::npos; p = s.find(dir, p)) s.erase(p, dir.size());
        return s;
    };
    size_t n = 0;
    for (auto m : design.modules()) {
        if (m->has_attribute(ID::src)) m->set_src_attribute(fix(m->get_src_attribute()));
        std::vector<Wire *> wires(m->wires().begin(), m->wires().end());
        for (auto w : wires) {
            if (w->has_attribute(ID::src)) w->set_src_attribute(fix(w->get_src_attribute()));
            std::string name = id_str(design, w->name);
            if (name[0] == '$' && name.find(dir) != std::string::npos) {
                m->rename(w, fix(name));
                n++;
            }
        }
        std::vector<Cell *> cells(m->cells().begin(), m->cells().end());
        for (auto c : cells) {
            if (c->has_attribute(ID::src)) c->set_src_attribute(fix(c->get_src_attribute()));
            std::string name = id_str(design, c->name);
            if (name[0] == '$' && name.find(dir) != std::string::npos) {
                m->rename(c, fix(name));
                n++;
            }
        }
        std::vector<std::pair<std::string, RTLIL::Process *>> procs;
        for (auto &it : m->processes) procs.push_back({id_str(design, it.first), it.second});
        for (auto &[name, p] : procs) {
            if (p->has_attribute(ID::src)) p->set_src_attribute(fix(p->get_src_attribute()));
            // the decision tree's case and switch rules carry src attributes too
            std::vector<RTLIL::CaseRule *> todo{&p->root_case};
            while (!todo.empty()) {
                RTLIL::CaseRule *cr = todo.back();
                todo.pop_back();
                if (cr->has_attribute(ID::src)) cr->set_src_attribute(fix(cr->get_src_attribute()));
                for (auto sw : cr->switches) {
                    if (sw->has_attribute(ID::src)) sw->set_src_attribute(fix(sw->get_src_attribute()));
                    for (auto c : sw->cases) todo.push_back(c);
                }
            }
            if (name[0] == '$' && name.find(dir) != std::string::npos) {
                m->addProcess(fix(name), p);
                m->remove(p);
                n++;
            }
        }
    }
    return n;
}

size_t annotate(Design &design, rust::Str module, const rust::Vec<Annot> &annots) {
    std::string want(module);
    size_t n = 0;
    for (auto m : design.modules()) {
        if (uname(&design, m->name) != want) continue;
        dict<std::string, Wire *> wires;
        for (auto w : m->wires()) wires[uname(&design, w->name)] = w;
        for (auto &a : annots) {
            auto it = wires.find(std::string(a.wire));
            if (it == wires.end()) continue;
            it->second->set_string_attribute(id_add(design, "\\" + std::string(a.key)), std::string(a.value));
            n++;
        }
    }
    return n;
}

void log_message(rust::Str text) { log("%s", std::string(text).c_str()); }

namespace {
struct SynthAtf15xxPass : public Pass {
    SynthAtf15xxPass() : Pass("synth_atf15xx", "synthesise and fit for Microchip ATF15xx CPLDs (Rust core, cxx bridge)") {}
    void help() override {
        log("\n    synth_atf15xx [-top <module>] -part <part> [-c <constraints.acf>] -o <dir>\n");
        log("                  [-fmax <MHz>] [-grade <-10>] [-no-toggles] [-option KEY=VALUE]...\n");
        log("                  [-optimize area|speed|density] [-map auto|gates|words|abc-lut4|abc-lut6|abc-lut8]\n");
        log("                  [-check-json] [-no-annotate] [-write-back]\n\n");
        log("-write-back: afterwards the design is the fitted implementation: <top> with its own ports\n");
        log("over <top>_atf15xx, the chip's functional model for the fit's fuses (also written as\n");
        log("<dir>/<top>.fitted.v), so that stat, write_verilog and sim see what was fitted. Without\n");
        log("it the synthesized netlist stays and its wires get atf15xx_mc / atf15xx_pin attributes.\n\n");
        log("-optimize: the goal (default: the constraints file's `optimize`, else area), as for\n");
        log("`atf15xx-tool build --optimize`. -map: auto (default) maps the design in each of the\n");
        log("goal's candidate ways from the same RTLIL (Yosys gates and Yosys word-level cells lowered\n");
        log("by the Rust flow; for speed and density also ABC's LUT4 and LUT6 mappings), fits each and\n");
        log("keeps the best fit, as `atf15xx-tool build` does.\n\n");
        log("Run the ATF15xx synthesis script, read the netlist straight from RTLIL, fit it with the\n");
        log("open ATF15xx fitter, write <top>.jed, .svf, .fit, .pin, .pins.json, .map.json and\n");
        log(".timing.rpt into <dir>, and annotate each placed wire with atf15xx_mc / atf15xx_pin.\n");
        log("-check-json also builds the netlist through Yosys's JSON backend and requires both to\n");
        log("be identical (a self-check of the bridge).\n\n");
    }
    void execute(std::vector<std::string> args, RTLIL::Design *design) override {
        FitArgs a;
        a.out_dir = "out";
        a.grade = "-10";
        a.fmax = 0.0;
        a.check_json = false;
        a.annotate = true;
        a.write_back = false;
        a.toggles = true;
        a.map = "auto";
        a.optimize = "";
        size_t i;
        for (i = 1; i < args.size(); i++) {
            auto more = [&]() { return i + 1 < args.size(); };
            if (args[i] == "-top" && more()) { a.top = args[++i]; continue; }
            if (args[i] == "-part" && more()) { a.part = args[++i]; continue; }
            if (args[i] == "-c" && more()) {
                std::ifstream f(args[++i]);
                if (!f) log_error("cannot read %s\n", args[i].c_str());
                std::stringstream s;
                s << f.rdbuf();
                a.constraints = s.str();
                continue;
            }
            if (args[i] == "-o" && more()) { a.out_dir = args[++i]; continue; }
            if (args[i] == "-fmax" && more()) { a.fmax = atof(args[++i].c_str()); continue; }
            if (args[i] == "-grade" && more()) { a.grade = args[++i]; continue; }
            if (args[i] == "-check-json") { a.check_json = true; continue; }
            if (args[i] == "-no-annotate") { a.annotate = false; continue; }
            if (args[i] == "-write-back") { a.write_back = true; continue; }
            if (args[i] == "-no-toggles") { a.toggles = false; continue; }
            if (args[i] == "-map" && more()) { a.map = args[++i]; continue; }
            if (args[i] == "-optimize" && more()) { a.optimize = args[++i]; continue; }
            if (args[i] == "-option" && more()) { a.options.push_back(rust::String(args[++i])); continue; }
            break;
        }
        extra_args(args, i, design);
        log_header(design, "Executing SYNTH_ATF15XX pass (Rust core).\n");
        log_push();
        try {
            rust::String summary = synth_and_fit(*design, a);
            log_pop();
            log("%s\n", summary.c_str());
        } catch (const rust::Error &e) {
            log_pop();
            log_error("synth_atf15xx: %s\n", e.what());
        }
    }
} SynthAtf15xxPass;

// The path independence of synth_atf15xx on its own (spec F9.7), for scripts of one's own.
struct CanonicalNamesPass : public Pass {
    CanonicalNamesPass() : Pass("atf15xx_canonical_names", "strip the sources' common directory from private names and src attributes") {}
    void help() override {
        log("\n    atf15xx_canonical_names\n\n");
        log("Rewrite the private names of wires, cells and processes, and every src attribute, without\n");
        log("the directory the sources have in common, so that what follows does not depend on the path\n");
        log("they were read by (synth_atf15xx does this itself, after hierarchy).\n\n");
    }
    void execute(std::vector<std::string> args, RTLIL::Design *design) override {
        extra_args(args, 1, design);
        log("atf15xx_canonical_names: %zu names changed\n", canonical_names(*design));
    }
} CanonicalNamesPass;
} // namespace

} // namespace atf15xx
