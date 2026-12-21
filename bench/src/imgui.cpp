// The scenes of main.rs, built with Dear ImGui.

#include "imgui.h"
#include <stdio.h>

extern "C" void imgui_init()
{
    ImGui::CreateContext();
    ImGuiIO& io = ImGui::GetIO();
    io.DisplaySize = ImVec2(1600, 1000);
    io.IniFilename = NULL;
    io.BackendFlags |= ImGuiBackendFlags_RendererHasVtxOffset | ImGuiBackendFlags_RendererHasTextures;
}

static void Widgets()
{
    static bool checked = true;
    static int choice = 0;
    ImGui::SetNextWindowPos(ImVec2(10, 10));
    ImGui::SetNextWindowSize(ImVec2(1500, 980));
    ImGui::Begin("Widgets");
    for (int i = 0; i < 30; i++)
    {
        ImGui::PushID(i);
        ImGui::Text("Row");
        ImGui::SameLine();
        ImGui::Button("Button");
        ImGui::SameLine();
        ImGui::Checkbox("Checkbox", &checked);
        ImGui::SameLine();
        ImGui::RadioButton("One", &choice, 0);
        ImGui::SameLine();
        ImGui::RadioButton("Two", &choice, 1);
        ImGui::SameLine();
        ImGui::ProgressBar(0.4f, ImVec2(200, 0), "");
        ImGui::SameLine();
        ImGui::SmallButton("Small");
        ImGui::PopID();
    }
    ImGui::End();
}

static void Windows()
{
    char name[32];
    for (int i = 0; i < 100; i++)
    {
        snprintf(name, sizeof(name), "Window %d", i);
        ImGui::SetNextWindowPos(ImVec2(10.0f + (i % 10) * 158, 10.0f + (i / 10) * 98));
        ImGui::SetNextWindowSize(ImVec2(150, 90));
        ImGui::Begin(name);
        ImGui::Text("Text");
        ImGui::Button("Button");
        ImGui::End();
    }
}

static void Clipped()
{
    ImGui::SetNextWindowPos(ImVec2(10, 10));
    ImGui::SetNextWindowSize(ImVec2(400, 900));
    ImGui::Begin("Clipped");
    for (int i = 0; i < 5000; i++)
    {
        ImGui::PushID(i);
        ImGui::Button("Button");
        ImGui::PopID();
    }
    ImGui::End();
}

static void Text()
{
    ImGui::SetNextWindowPos(ImVec2(10, 10));
    ImGui::SetNextWindowSize(ImVec2(1500, 980));
    ImGui::Begin("Text");
    for (int i = 0; i < 45; i++)
        ImGui::Text("%04d: The quick brown fox jumps over the lazy dog, and then it does so once more, just to be sure of it.", i);
    ImGui::End();
}

extern "C" void imgui_frame(int scene, int* vertices, int* commands)
{
    ImGuiIO& io = ImGui::GetIO();
    io.DeltaTime = 1.0f / 60.0f;
    ImGui::NewFrame();
    switch (scene)
    {
    case 0: Widgets(); break;
    case 1: Windows(); break;
    case 2: Clipped(); break;
    case 3: Text(); break;
    }
    ImGui::Render();
    ImDrawData* data = ImGui::GetDrawData();
    if (data->Textures != NULL)
        for (ImTextureData* tex : *data->Textures)
        {
            if (tex->Status == ImTextureStatus_WantDestroy)
            {
                tex->SetTexID(ImTextureID_Invalid);
                tex->SetStatus(ImTextureStatus_Destroyed);
            }
            else if (tex->Status != ImTextureStatus_OK)
            {
                tex->SetTexID((ImTextureID)1);
                tex->SetStatus(ImTextureStatus_OK);
            }
        }
    *vertices = data->TotalVtxCount;
    *commands = 0;
    for (ImDrawList* list : data->CmdLists)
        *commands += list->CmdBuffer.Size;
}
