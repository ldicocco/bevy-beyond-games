Part III returns to simulation. Volume 1 gave every agent its own random stream by
hand so that results did not depend on the order in which systems ran; here a crate
does the same with less code and more guarantees. Then the rules themselves leave
the compiled program: users write dispatch and maintenance rules in a scripting
language, and the simulation runs them without a rebuild.
