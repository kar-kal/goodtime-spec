FROM debian:bookworm-slim

RUN useradd --system --uid 10001 --create-home tenant
COPY gts /usr/local/bin/gts
RUN chmod 0755 /usr/local/bin/gts

USER 10001:10001
WORKDIR /data/tenant
ENTRYPOINT ["/usr/local/bin/gts"]
