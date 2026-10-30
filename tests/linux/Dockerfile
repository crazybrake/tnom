ARG DIGEST_HEAD=9181b56c2a21ab1d5e73cffe04fc7624
ARG DIGEST_TAIL=26d30aa7fac3c91141dd033f49a7fc8b
FROM rust:1.99.1-bookworm@sha256:${DIGEST_HEAD}${DIGEST_TAIL}

RUN apt-get update && apt-get install -y --no-install-recommends \
    libncurses-dev pkg-config python3 python3-pip \
    && rm -rf /var/lib/apt/lists/*

COPY scripts/requirements-pty.txt /tmp/requirements-pty.txt
RUN python3 -m pip install --break-system-packages \
    --no-cache-dir -r /tmp/requirements-pty.txt \
    && rm /tmp/requirements-pty.txt

ENV TERM=xterm
ENV LANG=C.UTF-8
ENV LC_ALL=C.UTF-8
ENV CARGO_HOME=/cargo
ENV CARGO_TARGET_DIR=/target
WORKDIR /src

CMD ["python3", "scripts/prove_first_chat.py", \
     "--bin-dir", "/target/debug"]
