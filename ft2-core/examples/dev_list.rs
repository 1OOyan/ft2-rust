// device-list probe: a pipe for humans and scripts
#![allow(clippy::print_stdout)]
use cpal::traits::{DeviceTrait, HostTrait};
fn main() {
    let host = cpal::default_host();
    println!("== output");
    if let Ok(d) = host.output_devices() {
        for x in d {
            println!("{:?}", x.description().map(|d| d.name().to_string()));
        }
    }
    println!("== input");
    if let Ok(d) = host.input_devices() {
        for x in d {
            println!("{:?}", x.description().map(|d| d.name().to_string()));
        }
    }
}
