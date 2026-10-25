# Runs in the VM (copy it to payload/test.sh, next to ch16_can).
# ANCHOR: vcan
# A virtual CAN interface: frames written to it reach every other socket on
# it, as on a bus, without a controller or a transceiver.
ip link add dev vcan0 type vcan
ip link set vcan0 up
# ANCHOR_END: vcan
echo "--- ch16_can --interface vcan0 --simulate-drive --for 4"
./ch16_can --interface vcan0 --simulate-drive --for 4
echo "--- ch16_can (can0 does not exist here)"
./ch16_can --for 1
echo "    [test] exit code $?"
