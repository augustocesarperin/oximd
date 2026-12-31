FROM gcr.io/distroless/cc-debian13
ARG TARGETARCH
COPY --chmod=755 $TARGETARCH/oximd /usr/local/bin/oximd
WORKDIR /data
ENTRYPOINT ["oximd"]
