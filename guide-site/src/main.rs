//! Command line of the guide's site generator: reads the guide folder and the
//! output folder from its arguments and leaves the rest to the library
//! ([`agg_gui_guide_site::generate`]).

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [guide_dir, out_dir] = args.as_slice() else {
        eprintln!("usage: agg-gui-guide-site <guide-dir> <out-dir>");
        return ExitCode::from(2);
    };
    match agg_gui_guide_site::generate(Path::new(guide_dir), Path::new(out_dir)) {
        Ok(pages) => {
            println!(
                "wrote {} pages to {}",
                pages.len(),
                Path::new(out_dir).display()
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("the guide was not built:\n{error}");
            ExitCode::FAILURE
        }
    }
}
