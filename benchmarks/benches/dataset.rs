use core::error::Error;
use criterion::{criterion_group, criterion_main, Criterion};
use prost::bytes::Buf;
use prost::Message;

pub mod benchmarks {
    include!(concat!(env!("OUT_DIR"), "/benchmarks.rs"));

    pub mod dataset {
        pub fn google_message1_proto2() -> &'static [u8] {
            include_bytes!("../../third_party/old_protobuf_benchmarks/datasets/google_message1/proto2/dataset.google_message1_proto2.pb")
        }

        pub fn google_message1_proto3() -> &'static [u8] {
            include_bytes!("../../third_party/old_protobuf_benchmarks/datasets/google_message1/proto3/dataset.google_message1_proto3.pb")
        }

        pub fn google_message2() -> &'static [u8] {
            include_bytes!("../../third_party/old_protobuf_benchmarks/datasets/google_message2/dataset.google_message2.pb")
        }
    }

    pub mod proto2 {
        include!(concat!(env!("OUT_DIR"), "/benchmarks.proto2.rs"));
    }
    pub mod proto3 {
        include!(concat!(env!("OUT_DIR"), "/benchmarks.proto3.rs"));
    }

    pub mod micro {
        include!(concat!(env!("OUT_DIR"), "/benchmarks.micro.rs"));
    }
}

use crate::benchmarks::BenchmarkDataset;

fn load_dataset(dataset: &[u8]) -> Result<BenchmarkDataset, Box<dyn Error>> {
    Ok(BenchmarkDataset::decode(dataset)?)
}

fn benchmark_dataset<M>(criterion: &mut Criterion, name: &str, dataset: &'static [u8])
where
    M: prost::Message + Default + 'static,
{
    let mut group = criterion.benchmark_group(format!("dataset/{name}"));

    group.bench_function("merge", move |b| {
        let dataset = load_dataset(dataset).unwrap();
        let mut message = M::default();
        b.iter(|| {
            for buf in &dataset.payload {
                message.clear();
                message.merge(buf.as_slice()).unwrap();
                std::hint::black_box(&message);
            }
        });
    });

    // Keep the pre-specialization dispatch loop as a benchmark baseline. This
    // isolates the generated contiguous-input decoder from allocation and
    // message representation changes.
    group.bench_function("merge_generic_key_dispatch", move |b| {
        let dataset = load_dataset(dataset).unwrap();
        let mut message = M::default();
        b.iter(|| {
            for encoded in &dataset.payload {
                message.clear();
                let mut buf = encoded.as_slice();
                let ctx = prost::encoding::DecodeContext::default();
                while buf.has_remaining() {
                    let (tag, wire_type) = prost::encoding::decode_key(&mut buf).unwrap();
                    message
                        .merge_field(tag, wire_type, &mut buf, ctx.clone())
                        .unwrap();
                }
                std::hint::black_box(&message);
            }
        });
    });

    group.bench_function("encode", move |b| {
        let messages = load_dataset(dataset)
            .unwrap()
            .payload
            .iter()
            .map(Vec::as_slice)
            .map(M::decode)
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let mut buf = Vec::with_capacity(messages.iter().map(M::encoded_len).sum::<usize>());
        b.iter(|| {
            buf.clear();
            for message in &messages {
                message.encode(&mut buf).unwrap();
            }
            std::hint::black_box(&buf);
        });
    });

    group.bench_function("encoded_len", move |b| {
        let messages = load_dataset(dataset)
            .unwrap()
            .payload
            .iter()
            .map(Vec::as_slice)
            .map(M::decode)
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        b.iter(|| {
            let encoded_len = messages.iter().map(M::encoded_len).sum::<usize>();
            std::hint::black_box(encoded_len)
        });
    });
}

fn benchmark_merge_case<M>(criterion: &mut Criterion, name: &str, encoded: Vec<u8>)
where
    M: prost::Message + Default + 'static,
{
    let mut group = criterion.benchmark_group(format!("merge_case/{name}"));

    group.bench_function("merge", |b| {
        let mut message = M::default();
        b.iter(|| {
            message.clear();
            message.merge(encoded.as_slice()).unwrap();
            std::hint::black_box(&message);
        });
    });

    group.bench_function("decode_fresh", |b| {
        b.iter(|| {
            let message = M::decode(encoded.as_slice()).unwrap();
            std::hint::black_box(message);
        });
    });

    group.bench_function("merge_generic_key_dispatch", |b| {
        let mut message = M::default();
        b.iter(|| {
            message.clear();
            let mut buf = encoded.as_slice();
            let ctx = prost::encoding::DecodeContext::default();
            while buf.has_remaining() {
                let (tag, wire_type) = prost::encoding::decode_key(&mut buf).unwrap();
                message
                    .merge_field(tag, wire_type, &mut buf, ctx.clone())
                    .unwrap();
            }
            std::hint::black_box(&message);
        });
    });
}

fn sparse_payload(tags: &[u32]) -> Vec<u8> {
    let mut encoded = Vec::new();
    for &tag in tags {
        prost::encoding::encode_key(tag, prost::encoding::WireType::Varint, &mut encoded);
        prost::encoding::encode_varint(u64::from(tag), &mut encoded);
    }
    encoded
}

fn benchmark_sparse_case(criterion: &mut Criterion, name: &str, tags: &[u32]) {
    let encoded = sparse_payload(tags);
    benchmark_merge_case::<benchmarks::micro::SparseMessage>(
        criterion,
        &format!("sparse/{name}/redirect"),
        encoded.clone(),
    );
    benchmark_merge_case::<benchmarks::micro::SparseMessageNoRedirect>(
        criterion,
        &format!("sparse/{name}/no_redirect"),
        encoded,
    );
}

fn sparse(criterion: &mut Criterion) {
    benchmark_sparse_case(criterion, "1_of_15", &[15]);
    benchmark_sparse_case(criterion, "4_of_15", &[1, 5, 10, 15]);
    benchmark_sparse_case(criterion, "8_of_15", &[1, 3, 5, 7, 9, 11, 13, 15]);
    benchmark_sparse_case(
        criterion,
        "12_of_15",
        &[1, 2, 3, 5, 6, 7, 9, 10, 11, 13, 14, 15],
    );
    benchmark_sparse_case(
        criterion,
        "15_of_15",
        &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    );
    benchmark_sparse_case(criterion, "5_of_15_reverse", &[15, 12, 8, 4, 1]);
    benchmark_sparse_case(criterion, "5_of_15_unknown", &[1, 4, 8, 12, 15, 100]);
}

fn nested(criterion: &mut Criterion) {
    let mut message = benchmarks::micro::NestedMessage::default();
    for value in (0..16).rev() {
        message = benchmarks::micro::NestedMessage {
            value,
            child: Some(Box::new(message)),
        };
    }
    benchmark_merge_case::<benchmarks::micro::NestedMessage>(
        criterion,
        "nested",
        message.encode_to_vec(),
    );
}

fn packed_varints(criterion: &mut Criterion) {
    let message = benchmarks::micro::PackedVarints {
        values: (0..256).map(|value| value * 17).collect(),
        signed_values: (-128..128).collect(),
    };
    benchmark_merge_case::<benchmarks::micro::PackedVarints>(
        criterion,
        "packed_varints",
        message.encode_to_vec(),
    );
}

fn map(criterion: &mut Criterion) {
    let message = benchmarks::micro::MapMessage {
        values: (0..32)
            .map(|value| (value, format!("value-{value}")))
            .collect(),
    };
    benchmark_merge_case::<benchmarks::micro::MapMessage>(
        criterion,
        "map",
        message.encode_to_vec(),
    );
}

macro_rules! dataset {
    ($name: ident, $ty: ty) => {
        fn $name(criterion: &mut Criterion) {
            benchmark_dataset::<$ty>(
                criterion,
                stringify!($name),
                crate::benchmarks::dataset::$name(),
            );
        }
    };
}

dataset!(
    google_message1_proto2,
    crate::benchmarks::proto2::GoogleMessage1
);
dataset!(
    google_message1_proto3,
    crate::benchmarks::proto3::GoogleMessage1
);
dataset!(google_message2, crate::benchmarks::proto2::GoogleMessage2);

criterion_group!(
    dataset,
    google_message1_proto2,
    google_message1_proto3,
    google_message2,
);

criterion_group!(micro, sparse, nested, packed_varints, map);

criterion_main!(dataset, micro);
