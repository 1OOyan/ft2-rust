use ft2_core::data::SamplePcm;
use ft2_core::loader::delta::delta_decode_i8;
use ft2_core::saver::delta_encode;

#[test]
fn delta_encode_matches_the_loader_decoder() {
    let vals: Vec<i8> = vec![0, 4, -100, 100, -128, 127, 3, 3, 0, -1, 40, 4, 0, 19, -20];
    let pcm = SamplePcm::from_i8(&vals);
    let enc = delta_encode(&pcm, vals.len() as i32);
    let i8s: Vec<i8> = enc.iter().map(|b| *b as i8).collect();
    let dec = delta_decode_i8(&i8s);
    eprintln!(
        "at0..12: {:?} len {} logical {}",
        (0..12).map(|i| pcm.at(i)).collect::<Vec<_>>(),
        15,
        pcm.logical_len()
    );
    assert_eq!(dec, vals);
}
