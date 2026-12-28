"""Compare both generators on isolated Linux loopback."""
import json
import subprocess
import sys
import tempfile
import time

IMAGE = "mydns-burst:server"


def docker(*args):
    return subprocess.check_output(["docker", *args], text=True, timeout=40).strip()


def measure(target, mode, workload):
    with tempfile.NamedTemporaryFile("w") as names:
        names.writelines(f"ad{i}.example\n" for i in range(1000))
        names.flush()
        args = ["run", "--rm", network, "--cpuset-cpus=4-7"]
        if mode == "old":
            result = json.loads(docker(
                *args, "-v", names.name + ":/blocked:ro", "--entrypoint=/mydns-load",
                IMAGE, "run", "--server", "127.0.0.1:35464", "--seconds", "2",
                "--clients", "128", "--workload", workload, "--blocked", "/blocked"))
            latency = result["latencyUs"]
            values = [round(result["qps"]), latency["p50"], latency["p99"],
                      result["lost"], result["wrong"], result["idMismatches"]]
        else:
            values = docker(*args, "mydns-burst:v2", workload, mode, "2").split()
        print(target, mode, workload, *values, flush=True)


upstream = docker("run", "-d", "--network=none", "--cpuset-cpus=8-9",
                  "--entrypoint=/mydns-load", IMAGE, "upstream", "--bind", "127.0.0.1:35463")
network = "--network=container:" + upstream
try:
    for target in ["base", "synthetic"]:
        flags = ["-e", "SYNTHETIC=1"] if target == "synthetic" else []
        server = docker("run", "-d", network, "--cpuset-cpus=0-3", *flags, IMAGE, "base")
        try:
            time.sleep(0.6)
            assert "ready 4" in docker("logs", server)
            for mode in sys.argv[1:] or ["old", "4", "16"]:
                for workload in ["cached", "blocked", "upstream", "mixed"]:
                    measure(target, mode, workload)
        finally:
            docker("rm", "-f", server)
finally:
    docker("rm", "-f", upstream)
