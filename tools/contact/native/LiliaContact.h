#pragma once
#include <stdint.h>
#ifdef _WIN32
#ifdef LILIA_BUILD
#define LC __declspec(dllexport)
#else
#define LC __declspec(dllimport)
#endif
#else
#define LC __attribute__((visibility("default")))
#endif
#ifdef __cplusplus
extern "C" {
#endif
// xyz: tightly packed, skinned world-space metres. One instance per character.
// strata: 0 front hair, 1 clothing, 2 side locks, 3 wings, 4 tail, 5 rear hair.
// All three vertices of a triangle must share a stratum. Input topology is copied.
LC void* lc_create(int vertexCount,const uint8_t* strata,int indexCount,const uint32_t* triangles,float cellMetres,float clearanceMetres);
// Write fresh positions every frame. worldToChest is column-major, rigid and
// unscaled. Return 0 on success, negative on invalid data or allocation failure.
LC int lc_step(void* handle,float* xyz,const float* worldToChest,float seconds);
LC void lc_reset(void* handle);
LC void lc_destroy(void* handle);
#ifdef __cplusplus
}
#endif
