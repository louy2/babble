#![warn(
    clippy::all,
    clippy::pedantic,
    anonymous_parameters,
    elided_lifetimes_in_paths,
    missing_copy_implementations,
    missing_debug_implementations,
    single_use_lifetimes,
    trivial_casts,
    unreachable_pub,
    unused_lifetimes
)]
#![allow(clippy::non_ascii_literal)]

use babble::{
    ast_node::{combine_exprs, Expr, Pretty},
    experiments::Experiments,
    js_op::JsOp,
    js_parser::parse_js_to_expr,
};
use clap::Parser;
use egg::{AstSize, CostFunction, RecExpr};
use std::{
    fs,
    io::{self, Read},
    path::PathBuf,
};

#[derive(Parser)]
#[clap(version, author, about)]
struct Opts {
    /// The input file. If no file is specified, reads from stdin.
    #[clap(parse(from_os_str))]
    file: Option<PathBuf>,

    /// Whether to learn "library functions" with no arguments.
    #[clap(long)]
    learn_constants: bool,

    /// Maximum arity of functions to learn.
    #[clap(long)]
    max_arity: Option<usize>,

    /// The number of programs to anti-unify
    #[clap(long)]
    limit: Vec<usize>,

    /// The beam sizes to use for the beam extractor
    #[clap(long, default_value = "400")]
    beams: Vec<usize>,

    /// The number of libs to learn at a time
    #[clap(long, default_value = "1")]
    lps: Vec<usize>,

    /// The number of rounds of lib learning to run
    #[clap(long, default_value_t = 1)]
    rounds: usize,
}

fn main() {
    env_logger::init();
    let opts: Opts = Opts::parse();

    let input = opts
        .file
        .map_or_else(
            || {
                let mut buf = String::new();
                io::stdin().read_to_string(&mut buf).map(|_| buf)
            },
            fs::read_to_string,
        )
        .expect("Error reading input");

    // Parse JS to Exprs
    let prog: Vec<Expr<JsOp>> = parse_js_to_expr(&input);

    if prog.is_empty() {
        eprintln!("No expressions parsed from input.");
        return;
    }

    // For the sake of pretty printing
    {
        let initial_expr: RecExpr<_> = combine_exprs(prog.clone());
        let initial_cost = AstSize.cost_rec(&initial_expr);

        println!("Initial expression (cost {initial_cost}):");
        println!("{}", Pretty(&Expr::from(initial_expr)));
        println!();
    }

    let exps = Experiments::gen(
        prog,
        &[], // no test exprs
        &[], // no dsrs for now
        opts.beams.clone(),
        &opts.lps,
        opts.rounds,
        (), // extra
        opts.learn_constants,
        opts.max_arity,
    );

    println!("running...");
    exps.run("js_babble_results.csv");
}
