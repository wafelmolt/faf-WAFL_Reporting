# Liquibase + the DuckDB JDBC driver (same DuckDB version as the Grafana plugin, so the file is readable by it).
FROM liquibase/liquibase:5.0.5
ADD https://repo1.maven.org/maven2/org/duckdb/duckdb_jdbc/1.5.6.0/duckdb_jdbc-1.5.6.0.jar /liquibase/lib/
USER root
RUN chmod 644 /liquibase/lib/duckdb_jdbc-1.5.6.0.jar
# the changelog travels with the image (no bind mount): rebuild with `docker compose build db-init` after editing it
COPY changelog.sql /liquibase/changelog/changelog.sql
RUN chmod 644 /liquibase/changelog/changelog.sql
USER liquibase
