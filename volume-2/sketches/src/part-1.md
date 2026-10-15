Part I lays the foundations. Configuration moves out of code into YAML and TOML
assets with proper loading flows. Volume 1 gave every agent its own random stream by
hand; here a crate does the same with less code and more guarantees. Scenarios are
saved and restored, rules leave the compiled program for a scripting language, and
tokio and its neighbors take over the asynchronous work that Volume 1 did with threads
and channels. Last comes a model for sensors and actuators inside the ECS that looks
the same whether values come from a device, from the simulation or from a recording;
every later part uses it.
