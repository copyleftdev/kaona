//! Kaona's local adapter to the pinned WhatTheDiff in-memory API, Zig 0.14.
const std = @import("std");
const engine = @import("wtd");

const max_inputs = 16;
const max_bytes = 64 * 1024;
const ReportItem = struct {
    identity: []const u8,
    canonical: []const u8,
    occurrences: []const Occurrence,
};
const Occurrence = struct { artifact: u32, line: u32 };

fn analyze(alloc: std.mem.Allocator, reader: anytype, count: u32, out: anytype) !void {
    var inputs: [max_inputs]engine.Source = undefined;
    for (inputs[0..count], 0..) |*input, i| {
        const len = try reader.readInt(u32, .big);
        if (len > max_bytes) return error.ArtifactTooLarge;
        const content = try alloc.alloc(u8, len);
        try reader.readNoEof(content);
        input.* = .{ .name = try std.fmt.allocPrint(alloc, "{d}.json", .{i}), .content = content, .kind = .json };
    }
    const corpus = try engine.runSources(alloc, inputs[0..count], .{});
    if (corpus.skipped != 0 or corpus.artifacts.len != count) return error.IncompleteCorpus;
    const items = try alloc.alloc(ReportItem, corpus.store.count());
    for (items, 0..) |*item, index| {
        const observation = corpus.store.at(index);
        const occurrences = try alloc.alloc(Occurrence, observation.occurrences.items.len);
        for (occurrences, observation.occurrences.items) |*dst, src| {
            dst.* = .{ .artifact = src.artifact, .line = src.line };
        }
        if (observation.kind != .kv) return error.UnexpectedPrimitiveKind;
        const identity = std.fmt.bytesToHex(corpus.store.identityAt(index), .lower);
        item.* = .{
            .identity = try alloc.dupe(u8, &identity),
            .canonical = observation.canonical,
            .occurrences = occurrences,
        };
    }
    // The wire result is bounded before it is sent to the host.
    const buffer = try alloc.alloc(u8, 4 * 1024 * 1024);
    var stream = std.io.fixedBufferStream(buffer);
    try std.json.stringify(.{ .artifacts = count, .primitives = items }, .{}, stream.writer());
    try out.writeInt(u32, @intCast(stream.pos), .big);
    try out.writeAll(stream.getWritten());
}

pub fn main() !void {
    const reader = std.io.getStdIn().reader();
    const out = std.io.getStdOut().writer();
    // A zero count closes the session. The host issues at most 32 batches.
    for (0..33) |i| {
        const count = try reader.readInt(u32, .big);
        if (count == 0) return;
        if (count < 2 or count > max_inputs or i == 32) return error.InvalidBatch;
        var arena = std.heap.ArenaAllocator.init(std.heap.page_allocator);
        defer arena.deinit();
        try analyze(arena.allocator(), reader, count, out);
    }
}
