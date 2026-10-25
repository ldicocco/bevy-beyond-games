# Runs in the VM (copy it to payload/test.sh, next to ch16_gpio).
# ANCHOR: gpio_sim
# A simulated GPIO chip with 28 lines; lines 17 and 27 get the names they
# have on a Raspberry Pi's header, so ch16_gpio finds them unchanged.
G=/sys/kernel/config/gpio-sim/pi
mkdir $G $G/gpio-bank0
echo 28 > $G/gpio-bank0/num_lines
for i in 17 27; do
  mkdir $G/gpio-bank0/line$i
  echo GPIO$i > $G/gpio-bank0/line$i/name
done
echo 1 > $G/live
SIM=/sys/devices/platform/$(cat $G/dev_name)/$(cat $G/gpio-bank0/chip_name)
# The light barrier: low while a part interrupts the beam.
beam() { echo pull-down > $SIM/sim_gpio17/pull; }
clear() { echo pull-up > $SIM/sim_gpio17/pull; }
# ANCHOR_END: gpio_sim
echo "--- ch16_gpio --list"
./ch16_gpio --list
echo "--- ch16_gpio --for 10"
./ch16_gpio --for 10 &
sleep 1
# Three parts; the first one's edges bounce.
beam; clear; beam; clear; beam; sleep 0.4; clear
echo "    [test] the lamp's line reads $(cat $SIM/sim_gpio27/value)"
sleep 1.1; beam; sleep 0.4; clear
sleep 0.9; beam; sleep 0.4; clear
sleep 6
echo "    [test] the lamp's line reads $(cat $SIM/sim_gpio27/value)"
wait
echo "--- SIGTERM while the lamp is on"
./ch16_gpio &
P=$!
sleep 1; beam; sleep 0.3; clear; sleep 0.3
echo "    [test] the lamp's line reads $(cat $SIM/sim_gpio27/value), sending SIGTERM"
kill -TERM $P; wait $P
echo "    [test] exit code $?, the lamp's line reads $(cat $SIM/sim_gpio27/value)"
echo "--- SIGKILL while the lamp is on"
./ch16_gpio > /dev/null &
P=$!
sleep 1; beam; sleep 0.3; clear; sleep 0.3
echo "    [test] the lamp's line reads $(cat $SIM/sim_gpio27/value), sending SIGKILL"
kill -KILL $P; wait $P
echo "    [test] after the crash, the lamp's line reads $(cat $SIM/sim_gpio27/value)"
