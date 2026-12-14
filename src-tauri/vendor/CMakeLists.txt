# ClaudeDo builds whisper.cpp from here, as a part of something larger, and
# not from whisper.cpp's own folder. Built that way whisper.cpp leaves out
# what only its makers need: it writes nothing into its own source folder and
# it builds no tests and no examples. The source in whisper.cpp/ stays exactly
# as it was released (version 1.9.6).
#
# build.rs runs this and names every setting.
cmake_minimum_required(VERSION 3.14)
project(claudedo_voice C CXX)
add_subdirectory(whisper.cpp)
