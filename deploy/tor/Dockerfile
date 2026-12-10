# The tor of deploy/tor/compose.yaml, from the packages of Debian.
FROM debian:stable-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends tor \
    && rm -rf /var/lib/apt/lists/* \
    && install -d -o debian-tor -g debian-tor -m 0700 \
        /var/lib/tor/tnomd /var/lib/tor/data
COPY torrc /etc/tor/torrc
USER debian-tor
CMD ["tor", "-f", "/etc/tor/torrc"]
