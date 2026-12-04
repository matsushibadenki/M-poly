.DEFAULT_GOAL := all
NAME := M-poly
FILES_DSP := MPoly.cpp
FILES_UI :=

include $(DPF_PATH)/Makefile.plugins.mk

all: vst3 au

$(vst3) $(au) $(BUILD_DIR)/export$(APP_EXT): $(RUST_LIBRARY)
$(BUILD_DIR)/MPoly.cpp.o: DistrhoPluginInfo.h
