"""Transfer one immutable Kaona graph using an operator-configured S3 endpoint."""
import argparse
import gzip
import hashlib
import os
from pathlib import Path
import re
import shutil
import tempfile

import boto3

MAX_BYTES = 5_000_000_000
CHUNK = 1024 * 1024


def pull(client, bucket, key, directory, digest):
    directory.mkdir(parents=True, exist_ok=True)
    target = directory / (digest + ".sqlite")
    if target.exists():
        with target.open("rb") as existing:
            if hashlib.file_digest(existing, "sha256").hexdigest() != digest:
                raise ValueError("existing graph failed integrity check")
        return target
    response = client.get_object(Bucket=bucket, Key=key)
    with response["Body"] as body, tempfile.NamedTemporaryFile(dir=directory, delete=False) as stage:
        try:
            length = response["ContentLength"]
            if not 0 < length <= MAX_BYTES:
                raise ValueError("object exceeds supported size or is empty")
            sha = hashlib.sha256()
            size = 0
            with gzip.GzipFile(fileobj=body, mode="rb") as compressed:
                while block := compressed.read(CHUNK):
                    size += len(block)
                    if size > MAX_BYTES:
                        raise ValueError("expanded graph exceeds supported size")
                    sha.update(block)
                    stage.write(block)
            if sha.hexdigest() != digest:
                raise ValueError("download failed integrity check")
            stage.flush()
            os.fsync(stage.fileno())
            os.replace(stage.name, target)
            fd = os.open(directory, os.O_RDONLY)
            try:
                os.fsync(fd)
            finally:
                os.close(fd)
        finally:
            Path(stage.name).unlink(missing_ok=True)
    return target


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("operation", choices=("pull", "push"))
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--bucket", required=True)
    parser.add_argument("--endpoint-url")
    args = parser.parse_args()
    digest = args.sha256
    if not re.fullmatch("[a-f0-9]{64}", digest):
        parser.error("expected lowercase SHA-256 hex")
    key = f"graphs/v1/{digest[:2]}/{digest}.sqlite.gz"
    client = boto3.client("s3", endpoint_url=args.endpoint_url)
    if args.operation == "pull":
        print(pull(client, args.bucket, key, args.directory, digest))
        return
    with (args.directory / (digest + ".sqlite")).open("rb") as source:
        if not 0 < os.fstat(source.fileno()).st_size <= MAX_BYTES:
            raise ValueError("unsupported graph size")
        if hashlib.file_digest(source, "sha256").hexdigest() != digest:
            raise ValueError("local graph failed integrity check")
        source.seek(0)
        with tempfile.TemporaryFile() as packed:
            with gzip.GzipFile(filename="", fileobj=packed, mode="wb", compresslevel=6, mtime=0) as compressed:
                shutil.copyfileobj(source, compressed, CHUNK)
            if packed.tell() > MAX_BYTES:
                raise ValueError("compressed graph exceeds single-object limit")
            packed.seek(0)
            client.put_object(Bucket=args.bucket, Key=key, Body=packed, ContentType="application/gzip")
    print(key)


if __name__ == "__main__":
    main()
