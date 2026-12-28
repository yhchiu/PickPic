#!/bin/sh
# Stops a test that takes too long, and says so: limit.sh SECONDS COMMAND [ARG...]
seconds=$1
shift
timeout -k 10 "$seconds" "$@"
status=$?
case $status in 124 | 137) echo "FAIL  stopped, since it was not done after $seconds s" ;; esac
exit $status
