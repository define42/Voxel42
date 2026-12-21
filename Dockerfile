# Use the architecture-specific context prepared by make container-context.
FROM scratch
COPY voxel42-server /voxel42-server
COPY web /web
COPY --chown=10001:10001 data /data
USER 10001:10001
ENV VOXEL42_ADDR=0.0.0.0:8080 VOXEL42_WEB=/web VOXEL42_DB=/data/world.sqlite3
EXPOSE 8080
VOLUME ["/data"]
ENTRYPOINT ["/voxel42-server"]
