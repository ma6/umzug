// The rclone that ships inside Umzug: rclone's own main, but with only the
// commands and backends Umzug uses. Everything left out here (other
// backends, mount, serve, the web GUI) is not in the binary at all.
//
// Built by scripts/build-rclone.sh; the version is the one in go.mod.
package main

import (
	"github.com/rclone/rclone/cmd"

	// Commands: the remote control daemon, and version for checks.
	_ "github.com/rclone/rclone/cmd/rcd"
	_ "github.com/rclone/rclone/cmd/version"

	// Backends.
	_ "github.com/rclone/rclone/backend/local"
	_ "github.com/rclone/rclone/backend/onedrive"
	_ "github.com/rclone/rclone/backend/webdav"

	// rc calls Umzug relies on (sync/copy, operations/*), registered by
	// these packages; imported explicitly so they never depend on what
	// other packages happen to pull in.
	_ "github.com/rclone/rclone/fs/operations"
	_ "github.com/rclone/rclone/fs/sync"
)

func main() {
	cmd.Main()
}
