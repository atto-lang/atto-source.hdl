//! Size and clock speed on a real FPGA family, the Lattice ECP5. Ignored by
//! default because it needs `circt-opt`, `yosys`, `nextpnr-ecp5`, `ecppack`,
//! `iverilog` and `node` on PATH; CI runs it with pinned tools:
//!
//! ```text
//! cargo test --test ecp5 -- --ignored --nocapture
//! ```
//!
//! The speeds are the place-and-route tool's estimates for the slowest speed
//! grade. No board is involved.

use atto_hdl::{compile_int, Emit};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
/// Placement is random, so every design is placed with several seeds.
const SEEDS: [u32; 3] = [1, 2, 3];

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Run a tool and return its standard output. A missing or failing tool panics.
fn run(tool: &str, args: &[&str], dir: &Path) -> String {
    let out = Command::new(tool)
        .args(args)
        .current_dir(dir)
        .env("LC_ALL", "C")
        .output()
        .unwrap_or_else(|e| panic!("cannot run {tool}: {e}"));
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "{tool} {args:?} failed:\n{stdout}\n{stderr}"
    );
    stdout
}

struct Design {
    label: String,
    module: &'static str,
    source: String,
    backend: Emit,
    /// About 80% of the speed measured when this was written. Every seed must
    /// reach it, which catches a large loss of speed.
    floor_mhz: f64,
    /// A script that simulates this design, and its extra arguments.
    simulate: Option<(&'static str, Vec<String>)>,
}

/// An actor that adds `adds` message fields to its total in one turn. With no
/// additions it stores the message, which leaves only the actor itself.
fn adder(adds: usize, capacity: usize, cycles: u32) -> String {
    let fields: String = (0..adds.max(1))
        .map(|k| format!("  val int a{k};\n"))
        .collect();
    let value = if adds == 0 {
        "mail.value.a0".to_string()
    } else {
        (0..adds).fold("s.total".to_string(), |sum, k| {
            format!("{sum} + mail.value.a{k}")
        })
    };
    format!(
        "define class Add implements UnaryRequest<int> as
{fields}end

#[mailbox_capacity({capacity}), turn_cycles({cycles})]
define serial actor Adder as
  state {{
    let int total: 0
  }}

  receive(ActorMail<Add> mail): void ::
    val total = self.handle_state(critical-write |s| -> {{
      s.total = {value};
      return s.total
    }});
    mail.respond_with(total).or_throw();
  end
end
"
    )
}

/// An actor that answers with the value of `expr`, over the fields `a` and `b`
/// of a message and its last answer `s.last`.
fn scaler(ty: &str, expr: &str, cycles: u32) -> String {
    format!(
        "define class Scale implements UnaryRequest<{ty}> as
  val {ty} a;
  val {ty} b;
end

#[mailbox_capacity(2), turn_cycles({cycles})]
define serial actor Scaler as
  state {{
    let {ty} last: 0
  }}

  receive(ActorMail<Scale> mail): void ::
    val last = self.handle_state(critical-write |s| -> {{
      s.last = {expr};
      return s.last
    }});
    mail.respond_with(last).or_throw();
  end
end
"
    )
}

fn designs() -> Vec<Design> {
    let fixture =
        |path: &str| std::fs::read_to_string(format!("{ROOT}/tests/fixtures/{path}")).unwrap();
    let mut all = Vec::new();
    for backend in [Emit::SystemVerilog, Emit::Mlir] {
        let via = match backend {
            Emit::SystemVerilog => "sv",
            Emit::Mlir => "circt",
        };
        all.push(Design {
            label: format!("level-alarm pipeline ({via})"),
            module: "ores_level_alarm",
            source: fixture("actor-pipeline-v1/level-alarm.atto"),
            backend,
            floor_mhz: 160.0,
            simulate: Some(("actor-pipeline-rtl.mjs", vec![])),
        });
        all.push(Design {
            label: format!("accumulator ({via})"),
            module: "ores_Accumulator",
            source: fixture("clocked-actor-v1/accumulator.atto"),
            backend,
            floor_mhz: 110.0,
            simulate: Some(("clocked-actor-rtl.mjs", vec!["2".into()])),
        });
    }
    for (adds, capacity, cycles, floor_mhz) in [
        (0, 2, 1, 180.0),
        (2, 2, 1, 85.0),
        (4, 2, 1, 58.0),
        (8, 2, 1, 34.0),
        (8, 2, 2, 59.0),
        (8, 2, 4, 80.0),
        (8, 2, 8, 103.0),
        (1, 16, 1, 90.0),
        (1, 64, 1, 80.0),
    ] {
        all.push(Design {
            label: format!("{adds} int additions, mailbox {capacity}, cycles {cycles}"),
            module: "ores_Adder",
            source: adder(adds, capacity, cycles),
            backend: Emit::SystemVerilog,
            floor_mhz,
            simulate: None,
        });
    }
    let product = "mail.value.a * mail.value.b";
    for (ty, cycles, floor_mhz) in [
        ("u8", 1, 85.0),
        ("i8", 1, 70.0),
        ("u16", 1, 71.0),
        ("i16", 1, 72.0),
        ("i16", 2, 106.0),
        ("u32", 2, 72.0),
        ("i32", 2, 72.0),
        ("i32", 3, 93.0),
        ("i32", 4, 98.0),
        ("u64", 4, 75.0),
        ("i64", 4, 79.0),
        ("i64", 6, 84.0),
        ("i64", 8, 88.0),
    ] {
        for (backend, via) in [(Emit::SystemVerilog, "sv"), (Emit::Mlir, "circt")] {
            all.push(Design {
                label: format!("{ty} multiplication, cycles {cycles} ({via})"),
                module: "ores_Scaler",
                source: scaler(ty, product, cycles),
                backend,
                floor_mhz,
                simulate: Some((
                    "multiply-actor-rtl.mjs",
                    vec![ty.into(), cycles.to_string()],
                )),
            });
        }
    }
    for (ty, cycles, floor_mhz) in [
        ("i8", 4, 80.0),
        ("i16", 9, 89.0),
        ("i32", 17, 75.0),
        ("i64", 66, 88.0),
    ] {
        all.push(Design {
            label: format!("{ty} division, cycles {cycles}"),
            module: "ores_Scaler",
            source: scaler(ty, "Integer.div_trunc(mail.value.a, mail.value.b)", cycles),
            backend: Emit::SystemVerilog,
            floor_mhz,
            simulate: Some((
                "multiply-actor-rtl.mjs",
                vec![ty.into(), cycles.to_string(), "div_trunc".into()],
            )),
        });
    }
    for (ty, cycles, floor_mhz) in [("i16", 1, 70.0), ("i32", 4, 88.0), ("i64", 6, 81.0)] {
        all.push(Design {
            label: format!("{ty} multiplication and addition, cycles {cycles}"),
            module: "ores_Scaler",
            source: scaler(ty, &format!("s.last + {product}"), cycles),
            backend: Emit::SystemVerilog,
            floor_mhz,
            simulate: None,
        });
    }
    all
}

/// What the ECP5 multiplier block does when its registers are unused, as here.
/// Yosys only knows it as a black box.
fn multiplier() -> String {
    let bits = |port: &str, width: usize| {
        let bits: Vec<String> = (0..width).rev().map(|k| format!("{port}{k}")).collect();
        bits.join(", ")
    };
    let mut inputs = vec!["SIGNEDA, SIGNEDB, SOURCEA, SOURCEB".to_string()];
    for port in ["A", "B", "C", "SRIA", "SRIB"] {
        inputs.push(bits(port, 18));
    }
    for port in ["CLK", "CE", "RST"] {
        inputs.push(bits(port, 4));
    }
    format!(
        "module MULT18X18D(input {}, output {});
  wire signed [18:0] a = {{SIGNEDA & A17, {}}}, b = {{SIGNEDB & B17, {}}};
  assign {{{}}} = a * b;
endmodule
",
        inputs.join(", "),
        bits("P", 36),
        bits("A", 18),
        bits("B", 18),
        bits("P", 36),
    )
}

/// The data ports of a module as (is an input, width, name), from our own
/// SystemVerilog. Both back ends use the same ports.
fn ports(sv: &str, module: &str) -> Vec<(bool, usize, String)> {
    let header = sv
        .split_once(&format!("module {module}(\n"))
        .unwrap_or_else(|| panic!("no module {module}"))
        .1
        .split_once(");")
        .unwrap()
        .0;
    header
        .lines()
        .map(|line| {
            let line = line.trim().trim_end_matches(',').replace(" signed ", " ");
            let words: Vec<&str> = line.split(' ').collect();
            let width = match words[..] {
                [_, "logic", _] => 1,
                [_, "logic", range, _] => {
                    let high = range.strip_prefix('[').and_then(|r| r.strip_suffix(":0]"));
                    high.unwrap().parse::<usize>().unwrap() + 1
                }
                _ => panic!("unexpected port: {line}"),
            };
            (
                words[0] == "input",
                width,
                words[words.len() - 1].to_string(),
            )
        })
        .filter(|(_, _, name)| name != "clk")
        .collect()
}

/// Put registers around a design, so that every path into, through and out of
/// it counts towards the clock speed. Inputs are shifted in and outputs shifted
/// out, because the wide designs have more ports than the chip has pins.
fn harness(module: &str, ports: &[(bool, usize, String)]) -> String {
    let (mut inputs, mut outputs, mut connections) = (0, 0, String::new());
    for (input, width, name) in ports {
        let (bus, at) = if *input {
            ("given", &mut inputs)
        } else {
            ("seen", &mut outputs)
        };
        connections += &format!(", .{name}({bus}[{at} +: {width}])");
        *at += width;
    }
    format!(
        "module top(input clk, input si, input load, output so);
  reg [{}:0] given; wire [{}:0] seen; reg [{1}:0] kept;
  always @(posedge clk) given <= {{given, si}};
  always @(posedge clk) kept <= load ? seen : {{kept, 1'b0}};
  assign so = kept[{1}];
  {module} dut(.clk(clk){connections});
endmodule
",
        inputs - 1,
        outputs - 1
    )
}

/// How many of each FPGA cell the design itself needs, without the harness.
fn cells(netlist: &Path, module: &str) -> BTreeMap<String, usize> {
    let json: Value = serde_json::from_str(&std::fs::read_to_string(netlist).unwrap()).unwrap();
    let mut counts = BTreeMap::new();
    for cell in json["modules"][module]["cells"]
        .as_object()
        .unwrap()
        .values()
    {
        let kind = cell["type"].as_str().unwrap();
        // A note about the source for debuggers, not hardware.
        if kind != "$scopeinfo" {
            *counts.entry(kind.to_string()).or_insert(0) += 1;
        }
    }
    // Anything else would be a latch, a memory or an unresolved module.
    for kind in counts.keys() {
        assert!(
            [
                "LUT4",
                "CCU2C",
                "PFUMX",
                "L6MUX21",
                "TRELLIS_FF",
                "MULT18X18D"
            ]
            .contains(&kind.as_str()),
            "unexpected cell {kind} in {module}: {counts:?}"
        );
    }
    counts
}

struct Speed {
    mhz: f64,
    /// Nanoseconds on the slowest register-to-register path, by kind.
    path: BTreeMap<String, f64>,
}

fn speed(report: &Path) -> Speed {
    let json: Value = serde_json::from_str(&std::fs::read_to_string(report).unwrap()).unwrap();
    let clocks = json["fmax"].as_object().unwrap();
    assert_eq!(clocks.len(), 1, "expected one clock: {clocks:?}");
    let (clock, fmax) = clocks.iter().next().unwrap();
    let edge = format!("posedge {clock}");
    let mut path = BTreeMap::new();
    for found in json["critical_paths"].as_array().unwrap() {
        if found["from"] == edge.as_str() && found["to"] == edge.as_str() {
            for step in found["path"].as_array().unwrap() {
                *path
                    .entry(step["type"].as_str().unwrap().to_string())
                    .or_insert(0.0) += step["delay"].as_f64().unwrap();
            }
        }
    }
    assert!(!path.is_empty(), "no register-to-register path reported");
    Speed {
        mhz: fmax["achieved"].as_f64().unwrap(),
        path,
    }
}

/// Run every job, a few at a time, and return the results in order.
fn in_parallel<T: Send>(jobs: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<T>>> = Mutex::new((0..jobs).map(|_| None).collect());
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let job = next.fetch_add(1, Ordering::Relaxed);
                if job >= jobs {
                    return;
                }
                let result = work(job);
                results.lock().unwrap()[job] = Some(result);
            });
        }
    });
    let results = results.into_inner().unwrap();
    results.into_iter().map(Option::unwrap).collect()
}

/// Synthesize a design, check that the FPGA cells still behave, and leave
/// `top.json` ready for placement. Returns the design's own cells.
fn synthesize(design: &Design, dir: &Path) -> BTreeMap<String, usize> {
    let ours = compile_int(&design.source, Emit::SystemVerilog).unwrap();
    let rtl = match design.backend {
        Emit::SystemVerilog => ours.clone(),
        Emit::Mlir => {
            let mlir = compile_int(&design.source, Emit::Mlir).unwrap();
            std::fs::write(dir.join("design.mlir"), mlir).unwrap();
            let args = "design.mlir --lower-seq-to-sv --export-verilog -o /dev/null";
            run("circt-opt", &args.split(' ').collect::<Vec<_>>(), dir)
        }
    };
    let module = design.module;
    std::fs::write(dir.join("design.sv"), rtl).unwrap();
    std::fs::write(dir.join("top.sv"), harness(module, &ports(&ours, module))).unwrap();
    std::fs::write(dir.join("multiplier.v"), multiplier()).unwrap();
    // `cells_sim.v` turns each FPGA cell back into plain Verilog, so that the
    // synthesized circuit can be simulated.
    let alone = format!(
        "read_verilog -sv design.sv; synth_ecp5 -top {module}; check -assert; \
         write_json cells.json; techmap -map multiplier.v; techmap -autoproc -map +/ecp5/cells_sim.v; \
         write_verilog -noattr netlist.v"
    );
    run("yosys", &["-Q", "-T", "-q", "-p", &alone], dir);
    let top = "read_verilog -sv design.sv top.sv; \
               synth_ecp5 -top top -json top.json; check -assert";
    run("yosys", &["-Q", "-T", "-q", "-p", top], dir);
    if let Some((script, arguments)) = &design.simulate {
        let script = format!("{ROOT}/tests/{script}");
        let mut args = vec![script.as_str(), "netlist.v"];
        args.extend(arguments.iter().map(String::as_str));
        let passed = run("node", &args, dir);
        assert!(passed.contains("_SIM_PASS: "), "{passed}");
        println!("{}, synthesized: {}", design.label, passed.trim());
    }
    cells(&dir.join("cells.json"), module)
}

/// Place and route for the 25k part in the slowest speed grade, and make the
/// file that would be loaded onto the chip.
fn place(seed: u32, dir: &Path) -> Speed {
    let (report, config) = (format!("report-{seed}.json"), format!("top-{seed}.config"));
    let seed = seed.to_string();
    let args = [
        "--25k",
        "--package",
        "CABGA381",
        "--speed",
        "6",
        "--json",
        "top.json",
        "--lpf-allow-unconstrained",
        // Out of reach on purpose: the tool then optimizes as far as it can.
        "--freq",
        "400",
        "--timing-allow-fail",
        "--seed",
        &seed,
        "--report",
        &report,
        "--textcfg",
        &config,
        "--quiet",
    ];
    run("nextpnr-ecp5", &args, dir);
    let bitstream = format!("top-{seed}.bit");
    run("ecppack", &[&config, &bitstream], dir);
    assert!(std::fs::metadata(dir.join(bitstream)).unwrap().len() > 0);
    speed(&dir.join(report))
}

#[test]
#[ignore = "needs circt-opt, yosys, nextpnr-ecp5, ecppack, iverilog and node"]
fn actors_fit_and_run_on_an_ecp5() {
    let dir = TempDir(std::env::temp_dir().join(format!("atto-hdl-ecp5-{}", std::process::id())));
    std::fs::create_dir(&dir.0).expect("fresh temporary directory");
    let designs = designs();
    let home = |k: usize| dir.0.join(k.to_string());
    let sizes = in_parallel(designs.len(), |k| {
        std::fs::create_dir(home(k)).unwrap();
        synthesize(&designs[k], &home(k))
    });
    let speeds = in_parallel(designs.len() * SEEDS.len(), |job| {
        place(SEEDS[job % SEEDS.len()], &home(job / SEEDS.len()))
    });
    println!(
        "| Design | LUTs | Flip-flops | Multipliers | MHz, worst to best seed | Slowest path |"
    );
    println!("| --- | ---: | ---: | ---: | ---: | --- |");
    let mut slowest = BTreeMap::new();
    for (k, design) in designs.iter().enumerate() {
        let runs = &speeds[k * SEEDS.len()..][..SEEDS.len()];
        let worst = runs.iter().min_by(|a, b| a.mhz.total_cmp(&b.mhz)).unwrap();
        let best = runs.iter().map(|s| s.mhz).fold(0.0, f64::max);
        let count = |kind: &str| sizes[k].get(kind).copied().unwrap_or(0);
        let path: Vec<String> = worst
            .path
            .iter()
            .map(|(kind, ns)| format!("{kind} {ns:.1} ns"))
            .collect();
        println!(
            "| {} | {} | {} | {} | {:.0} to {best:.0} | {} |",
            design.label,
            // A carry cell occupies two LUTs.
            count("LUT4") + 2 * count("CCU2C"),
            count("TRELLIS_FF"),
            count("MULT18X18D"),
            worst.mhz,
            path.join(", ")
        );
        slowest.insert(design.label.as_str(), worst.mhz);
    }
    for (design, size) in designs.iter().zip(&sizes) {
        println!("{}: {size:?}", design.label);
        let (label, mhz) = (&design.label, slowest[design.label.as_str()]);
        assert!(mhz >= design.floor_mhz, "{label} reaches only {mhz:.1} MHz");
    }
    // The measurement must notice a longer turn.
    assert!(
        slowest["8 int additions, mailbox 2, cycles 1"]
            < slowest["0 int additions, mailbox 2, cycles 1"],
        "{slowest:?}"
    );
    println!(
        "ECP5_PASS: {} designs placed with {} seeds each",
        designs.len(),
        SEEDS.len()
    );
}
