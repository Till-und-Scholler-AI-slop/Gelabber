// mingw-w64 13 spells three D3D12 macros that return a struct with one argument less than the
// Windows SDK does; the Windows ABI returns the struct through the hidden second argument.
#pragma once
#define COBJMACROS
#include <windows.h>
#include <d3d12.h>
#undef ID3D12DescriptorHeap_GetCPUDescriptorHandleForHeapStart
#undef ID3D12DescriptorHeap_GetGPUDescriptorHandleForHeapStart
#define ID3D12DescriptorHeap_GetCPUDescriptorHandleForHeapStart(T, out) \
    ((void (STDMETHODCALLTYPE *)(ID3D12DescriptorHeap *, D3D12_CPU_DESCRIPTOR_HANDLE *))(void *)(T)->lpVtbl->GetCPUDescriptorHandleForHeapStart)((T), (out))
#define ID3D12DescriptorHeap_GetGPUDescriptorHandleForHeapStart(T, out) \
    ((void (STDMETHODCALLTYPE *)(ID3D12DescriptorHeap *, D3D12_GPU_DESCRIPTOR_HANDLE *))(void *)(T)->lpVtbl->GetGPUDescriptorHandleForHeapStart)((T), (out))
