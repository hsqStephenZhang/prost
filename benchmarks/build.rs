use std::path::PathBuf;

static DATASET_PROTOS: &[&str] = &[
    "google_message1/proto2/benchmark_message1_proto2.proto",
    "google_message1/proto3/benchmark_message1_proto3.proto",
    "google_message2/benchmark_message2.proto",
];

fn main() {
    let old_protobuf_benchmarks = PathBuf::from("../third_party/old_protobuf_benchmarks");

    let mut benchmark_protos = vec![
        old_protobuf_benchmarks.join("benchmarks.proto"),
        PathBuf::from("proto/micro.proto"),
    ];
    benchmark_protos.extend(
        DATASET_PROTOS
            .iter()
            .map(|proto| old_protobuf_benchmarks.join("datasets").join(proto)),
    );
    let mut config = prost_build::Config::new();
    config.message_helper_attribute(
        ".benchmarks.micro.SparseMessage",
        "#[prost(decode_key_redirect = \"always\")]",
    );
    config.message_helper_attribute(
        ".benchmarks.micro.SparseMessageNoRedirect",
        "#[prost(decode_key_redirect = \"never\")]",
    );
    config.message_helper_attribute(
        ".benchmarks.micro.MapMessage",
        "#[prost(decode_key_redirect = \"never\")]",
    );
    config
        .compile_protos(
            &benchmark_protos,
            &[old_protobuf_benchmarks, PathBuf::from("proto")],
        )
        .unwrap();
}
